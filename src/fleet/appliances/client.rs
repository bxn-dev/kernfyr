use std::pin::Pin;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use http_body_util::{BodyExt, Full, Limited};
use hyper::body::Bytes;
use hyper::client::conn::{http1, http2};
use hyper::header::{CONNECTION, CONTENT_TYPE, HOST, HeaderValue};
use hyper::{Method, Request};
use hyper_util::rt::{TokioExecutor, TokioIo};
use openssl::ssl::{SslConnector, SslMethod, SslVerifyMode, SslVersion};
use openssl::x509::X509VerifyResult;
use serde_json::Value;
use tokio::net::TcpStream;
use tokio::time::timeout;
use tokio_openssl::SslStream;
use tokio_tungstenite::tungstenite::{Message, protocol::WebSocketConfig};
use tokio_tungstenite::{WebSocketStream, client_async_with_config};
use updater_link::checksum;

use super::{Access, Failure, Result};

const LIMIT: usize = 8 * 1024 * 1024;
const CONNECT: Duration = Duration::from_secs(10);

pub(super) struct Endpoint<'a> {
    host: &'a str,
    port: u16,
    pin: &'a str,
}

impl Access {
    pub(super) fn endpoint(&self) -> Endpoint<'_> {
        Endpoint {
            host: &self.host,
            port: self.port,
            pin: &self.pin,
        }
    }
}

impl Endpoint<'_> {
    pub(super) fn public(host: &str) -> Endpoint<'_> {
        Endpoint {
            host,
            port: 443,
            pin: "",
        }
    }

    fn authority(&self) -> String {
        if self.host.contains(':') {
            format!("[{}]:{}", self.host, self.port)
        } else {
            format!("{}:{}", self.host, self.port)
        }
    }

    async fn tls(&self, protocols: &[u8]) -> Result<SslStream<TcpStream>> {
        let mut builder =
            SslConnector::builder(SslMethod::tls_client()).map_err(|_| Failure::Trust)?;
        builder
            .set_min_proto_version(Some(SslVersion::TLS1_2))
            .map_err(|_| Failure::Trust)?;
        builder
            .set_alpn_protos(protocols)
            .map_err(|_| Failure::Trust)?;
        // A manually trusted leaf replaces CA validation, never hostname-only trust.
        // Compare DER before sending any HTTP, WS or authentication bytes.
        if !self.pin.is_empty() {
            builder.set_verify(SslVerifyMode::NONE);
        }
        let ssl = builder
            .build()
            .configure()
            .and_then(|cfg| cfg.into_ssl(self.host))
            .map_err(|_| Failure::Trust)?;
        let socket = TcpStream::connect((self.host, self.port))
            .await
            .map_err(|_| Failure::Connection)?;
        let mut stream = SslStream::new(ssl, socket).map_err(|_| Failure::Connection)?;
        if Pin::new(&mut stream).connect().await.is_err() {
            // A reboot can interrupt TLS before the peer even sends a certificate.
            return Err(
                if self.pin.is_empty() && stream.ssl().verify_result() != X509VerifyResult::OK {
                    Failure::Trust
                } else {
                    Failure::Connection
                },
            );
        }
        if !self.pin.is_empty() {
            let cert = stream.ssl().peer_certificate().ok_or(Failure::Trust)?;
            if checksum(&cert.to_der().map_err(|_| Failure::Trust)?) != self.pin {
                return Err(Failure::Trust);
            }
        }
        Ok(stream)
    }

    pub(super) async fn request(
        &self,
        method: Method,
        path: &'static str,
        auth: Option<(&'static str, &str)>,
        body: String,
    ) -> Result<Bytes> {
        self.send(method, path, auth, "application/json", body)
            .await
    }

    pub(super) async fn form(
        &self,
        path: &'static str,
        token: Option<&str>,
        body: String,
    ) -> Result<Bytes> {
        self.send(
            Method::POST,
            path,
            token.map(|token| ("x-syno-token", token)),
            "application/x-www-form-urlencoded",
            body,
        )
        .await
    }

    async fn send(
        &self,
        method: Method,
        path: &'static str,
        auth: Option<(&'static str, &str)>,
        content_type: &'static str,
        body: String,
    ) -> Result<Bytes> {
        // OPNsense 26.7 can truncate large HTTP/1.1 package inventories at 64 KiB.
        // Negotiate before sending the request; never replay a POST.
        let stream = timeout(CONNECT, self.tls(b"\x02h2\x08http/1.1"))
            .await
            .map_err(|_| Failure::Timeout)??;
        let h2 = stream.ssl().selected_alpn_protocol() == Some(b"h2");
        let authority = self.authority();
        let request = Request::builder().method(method);
        let mut request = if h2 {
            request.uri(format!("https://{authority}{path}"))
        } else {
            request
                .uri(path)
                .header(HOST, authority)
                .header(CONNECTION, "close")
        };
        // OPNsense parses the advertised JSON even for a bodyless GET.
        if !body.is_empty() {
            request = request.header(CONTENT_TYPE, content_type);
        }
        if let Some((key, credential)) = auth {
            let mut value = HeaderValue::from_str(credential).map_err(|_| Failure::Auth)?;
            value.set_sensitive(true);
            request = request.header(key, value);
        }
        let request = request
            .body(Full::new(Bytes::from(body)))
            .map_err(|_| Failure::Invalid)?;
        let io = TokioIo::new(stream);
        let limit = Duration::from_secs(180);
        timeout(limit, async {
            let response = if h2 {
                let (mut client, connection) = http2::handshake(TokioExecutor::new(), io)
                    .await
                    .map_err(|_| Failure::Connection)?;
                drop(tokio::spawn(timeout(limit, connection)));
                client.send_request(request).await
            } else {
                let (mut client, connection) = http1::handshake(io)
                    .await
                    .map_err(|_| Failure::Connection)?;
                drop(tokio::spawn(timeout(limit, connection)));
                client.send_request(request).await
            }
            .map_err(|_| Failure::Connection)?;
            match response.status().as_u16() {
                200 => {}
                401 | 403 => return Err(Failure::Auth),
                _ => return Err(Failure::Invalid),
            }
            Limited::new(response.into_body(), LIMIT)
                .collect()
                .await
                .map(|body| body.to_bytes())
                .map_err(|_| Failure::Invalid)
        })
        .await
        .map_err(|_| Failure::Timeout)?
    }

    pub(super) async fn socket(&self, path: &'static str) -> Result<Socket> {
        let url = format!("wss://{}{path}", self.authority());
        let config = WebSocketConfig::default()
            .max_message_size(Some(LIMIT))
            .max_frame_size(Some(LIMIT));
        timeout(CONNECT, async {
            let (stream, _) =
                client_async_with_config(url, self.tls(b"\x08http/1.1").await?, Some(config))
                    .await
                    .map_err(|_| Failure::Connection)?;
            Ok(Socket { stream, id: 0 })
        })
        .await
        .map_err(|_| Failure::Timeout)?
    }
}

pub(super) struct Socket {
    stream: WebSocketStream<SslStream<TcpStream>>,
    id: u64,
}

impl Socket {
    pub(super) async fn receive(&mut self, seconds: u64) -> Result<Value> {
        timeout(Duration::from_secs(seconds), async {
            loop {
                match self.stream.next().await {
                    Some(Ok(Message::Text(text))) => {
                        return serde_json::from_str(&text).map_err(|_| Failure::Invalid);
                    }
                    Some(Ok(Message::Ping(_) | Message::Pong(_))) => continue,
                    _ => return Err(Failure::Connection),
                }
            }
        })
        .await
        .map_err(|_| Failure::Timeout)?
    }

    pub(super) async fn send(&mut self, request: Value) -> Result<()> {
        let message = Message::text(request.to_string());
        timeout(CONNECT, self.stream.send(message))
            .await
            .map_err(|_| Failure::Timeout)?
            .map_err(|_| Failure::Connection)
    }

    pub(super) async fn call(&mut self, mut request: Value, seconds: u64) -> Result<Value> {
        self.id += 1;
        request["id"] = Value::from(self.id);
        self.send(request).await?;
        let response = self.receive(seconds).await?;
        if response["id"] != self.id {
            return Err(Failure::Invalid);
        }
        Ok(response)
    }
}
