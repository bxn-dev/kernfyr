use std::fmt;
use std::fs::{self, OpenOptions};
use std::io::{ErrorKind, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;
use std::pin::Pin as Pinned;
use std::str::FromStr;
use std::time::Duration;

use anyhow::{Context, Result, bail, ensure};
use futures_util::{SinkExt, StreamExt};
use openssl::asn1::Asn1Time;
use openssl::bn::BigNum;
use openssl::ec::{EcGroup, EcKey};
use openssl::hash::MessageDigest;
use openssl::nid::Nid;
use openssl::pkey::{PKey, Private};
use openssl::sha::sha256;
use openssl::sign::{Signer, Verifier};
use openssl::ssl::{Ssl, SslContext, SslMethod, SslVerifyMode, SslVersion};
use openssl::x509::{X509, X509NameBuilder};
use serde::Serialize;
use serde::de::DeserializeOwned;
use tokio::net::TcpStream;
use tokio::time::timeout;
use tokio_openssl::SslStream;
use tokio_tungstenite::tungstenite::{Message, protocol::WebSocketConfig};
use tokio_tungstenite::{WebSocketStream, accept_async_with_config, client_async_with_config};
use uuid::Uuid;

use crate::AgentUpdate;

const TIMEOUT: Duration = Duration::from_secs(8);
const MAX_BYTES: usize = 2 * 1024 * 1024;

/// SHA-256 of a single, explicitly trusted certificate, not a CA.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pin([u8; 32]);

impl FromStr for Pin {
    type Err = anyhow::Error;

    fn from_str(value: &str) -> Result<Self> {
        let value = value.trim().replace(':', "");
        ensure!(
            value.len() == 64 && value.bytes().all(|b| b.is_ascii_hexdigit()),
            "Invalid SHA-256 fingerprint"
        );
        let mut bytes = [0; 32];
        for (i, byte) in bytes.iter_mut().enumerate() {
            *byte = u8::from_str_radix(&value[2 * i..2 * i + 2], 16)?;
        }
        Ok(Self(bytes))
    }
}

impl fmt::Display for Pin {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for byte in self.0 {
            write!(f, "{byte:02x}")?;
        }
        Ok(())
    }
}

pub fn checksum(bytes: &[u8]) -> String {
    Pin(sha256(bytes)).to_string()
}

#[derive(Clone)]
pub struct Identity {
    key: PKey<Private>,
    certificate: X509,
    pub pin: Pin,
}

impl Identity {
    /// Never replace an existing identity, even if it is unreadable.
    pub fn load(path: &Path) -> Result<Self> {
        let pem = match fs::read(path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == ErrorKind::NotFound => {
                let bytes = generate()?;
                let mut file = OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .mode(0o600)
                    .open(path)?;
                file.write_all(&bytes)?;
                file.sync_all()?;
                bytes
            }
            Err(error) => return Err(error.into()),
        };
        let key = PKey::private_key_from_pem(&pem)?;
        let certificate = X509::from_pem(&pem)?;
        ensure!(
            certificate.public_key()?.public_eq(&key),
            "Identity key mismatch"
        );
        let pin = Pin(sha256(&certificate.to_der()?));
        Ok(Self {
            key,
            certificate,
            pin,
        })
    }

    pub async fn connect(&self, host: &str, port: u16, pin: Pin) -> Result<Channel> {
        timeout(TIMEOUT, async {
            let socket = TcpStream::connect((host, port)).await?;
            self.open(socket, pin, false).await
        })
        .await?
    }

    pub async fn accept(&self, socket: TcpStream, pin: Pin) -> Result<Channel> {
        timeout(TIMEOUT, self.open(socket, pin, true)).await?
    }

    async fn open(&self, socket: TcpStream, peer: Pin, server: bool) -> Result<Channel> {
        socket.set_nodelay(true)?;
        let mut context = SslContext::builder(SslMethod::tls())?;
        context.set_min_proto_version(Some(SslVersion::TLS1_3))?;
        context.set_private_key(&self.key)?;
        context.set_certificate(&self.certificate)?;
        let mut mode = SslVerifyMode::PEER;
        if server {
            mode |= SslVerifyMode::FAIL_IF_NO_PEER_CERT;
        }
        // The out-of-band pin is the trust root. No public CA or hostname can
        // authorize another certificate, even when the guest changes address.
        context.set_verify_callback(mode, move |_, ctx| {
            ctx.error_depth() == 0
                && ctx
                    .current_cert()
                    .and_then(|cert| cert.digest(MessageDigest::sha256()).ok())
                    .is_some_and(|digest| digest.as_ref() == peer.0)
        });
        let ssl = Ssl::new(&context.build())?;
        let mut tls = SslStream::new(ssl, socket)?;
        let config = Some(
            WebSocketConfig::default()
                .max_message_size(Some(MAX_BYTES))
                .max_frame_size(Some(MAX_BYTES)),
        );
        let ws = if server {
            Pinned::new(&mut tls).accept().await?;
            accept_async_with_config(tls, config).await?
        } else {
            Pinned::new(&mut tls).connect().await?;
            client_async_with_config("wss://updater-agent/v1", tls, config)
                .await?
                .0
        };
        Ok(Channel(ws))
    }
}

fn generate() -> Result<Vec<u8>> {
    let group = EcGroup::from_curve_name(Nid::X9_62_PRIME256V1)?;
    let key = PKey::from_ec_key(EcKey::generate(&group)?)?;
    let mut name = X509NameBuilder::new()?;
    name.append_entry_by_nid(Nid::COMMONNAME, "Kernfyr")?;
    let name = name.build();
    let mut cert = X509::builder()?;
    cert.set_version(2)?;
    let serial = BigNum::from_slice(Uuid::new_v4().as_bytes())?.to_asn1_integer()?;
    cert.set_serial_number(&serial)?;
    cert.set_subject_name(&name)?;
    cert.set_issuer_name(&name)?;
    cert.set_pubkey(&key)?;
    let start = Asn1Time::days_from_now(0)?;
    let end = Asn1Time::days_from_now(3650)?;
    cert.set_not_before(&start)?;
    cert.set_not_after(&end)?;
    cert.sign(&key, MessageDigest::sha256())?;
    let mut bytes = key.private_key_to_pem_pkcs8()?;
    bytes.extend(cert.build().to_pem()?);
    Ok(bytes)
}

pub struct Channel(WebSocketStream<SslStream<TcpStream>>);

fn signed_manifest(id: Uuid, update: &AgentUpdate) -> Result<Vec<u8>> {
    Ok(serde_json::to_vec(&("kernfyr:agent:v1", id, update))?)
}

impl Channel {
    pub async fn send(&mut self, data: &impl Serialize) -> Result<()> {
        let message = serde_json::to_string(data)?;
        ensure!(message.len() <= MAX_BYTES, "Protocol message too large");
        timeout(TIMEOUT, self.0.send(Message::text(message))).await??;
        Ok(())
    }

    pub async fn receive<T: DeserializeOwned>(&mut self) -> Result<T> {
        match self.0.next().await.context("Connection closed")?? {
            Message::Text(text) => Ok(serde_json::from_str(&text)?),
            _ => bail!("Unexpected frame or disconnect"),
        }
    }

    /// Follow an agent update job with its signature and bounded binary frames.
    pub async fn send_agent(
        &mut self,
        identity: &Identity,
        id: Uuid,
        update: &AgentUpdate,
        binary: &[u8],
    ) -> Result<()> {
        ensure!(update.matches(binary), "Agent artifact changed");
        let signature = {
            let mut signer = Signer::new(MessageDigest::sha256(), &identity.key)?;
            signer.sign_oneshot_to_vec(&signed_manifest(id, update)?)?
        };
        timeout(TIMEOUT, self.0.send(Message::binary(signature))).await??;
        for chunk in binary.chunks(256 * 1024) {
            timeout(TIMEOUT, self.0.send(Message::binary(chunk.to_vec()))).await??;
        }
        Ok(())
    }

    /// Only the pinned TLS peer can authorize the binary for this job.
    pub async fn receive_agent(&mut self, id: Uuid, update: &AgentUpdate) -> Result<Vec<u8>> {
        ensure!(update.valid_size(), "Invalid agent size");
        let Message::Binary(signature) = self.0.next().await.context("Missing signature")?? else {
            bail!("Expected agent signature");
        };
        {
            let peer = self
                .0
                .get_ref()
                .ssl()
                .peer_certificate()
                .context("Missing peer")?;
            let key = peer.public_key()?;
            let mut verifier = Verifier::new(MessageDigest::sha256(), &key)?;
            ensure!(
                verifier.verify_oneshot(&signature, &signed_manifest(id, update)?)?,
                "Invalid agent signature"
            );
        }
        let mut binary = Vec::with_capacity(update.size);
        while binary.len() < update.size {
            let Message::Binary(chunk) = self.0.next().await.context("Incomplete agent")?? else {
                bail!("Expected agent data");
            };
            ensure!(
                !chunk.is_empty() && chunk.len() <= update.size - binary.len(),
                "Invalid agent chunk"
            );
            binary.extend_from_slice(&chunk);
        }
        ensure!(update.matches(&binary), "Invalid agent checksum");
        Ok(binary)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Command, Event};
    use tokio::net::TcpListener;

    fn identity() -> Identity {
        let path = std::env::temp_dir().join(format!("updater-{}.pem", Uuid::new_v4()));
        let identity = Identity::load(&path).unwrap();
        assert_eq!(Identity::load(&path).unwrap().pin, identity.pin);
        fs::remove_file(path).unwrap();
        identity
    }

    async fn pair(
        controller: &Identity,
        agent: &Identity,
        agent_pin: Pin,
        controller_pin: Pin,
    ) -> (Result<Channel>, Result<Channel>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::join!(controller.connect("127.0.0.1", port, agent_pin), async {
            let (socket, _) = listener.accept().await?;
            agent.accept(socket, controller_pin).await
        })
    }

    #[tokio::test]
    async fn only_mutually_pinned_identities_can_exchange_messages() {
        let controller = identity();
        let agent = identity();
        let other = identity();

        for (agent_pin, controller_pin) in [(other.pin, controller.pin), (agent.pin, other.pin)] {
            let (client, server) = pair(&controller, &agent, agent_pin, controller_pin).await;
            assert!(client.is_err() && server.is_err());
        }

        let (client, server) = pair(&controller, &agent, agent.pin, controller.pin).await;
        let (mut client, mut server) = (client.unwrap(), server.unwrap());
        client.send(&Command::Ping).await.unwrap();
        assert!(matches!(server.receive().await.unwrap(), Command::Ping));
        server
            .send(&Event::Pong {
                reboot_required: true,
            })
            .await
            .unwrap();
        assert!(matches!(
            client.receive().await.unwrap(),
            Event::Pong {
                reboot_required: true
            }
        ));
    }

    #[tokio::test]
    async fn updates_are_bound_to_the_authorized_job_artifact_and_peer() -> Result<()> {
        let controller = identity();
        let agent = identity();
        let id = Uuid::new_v4();
        let bytes = vec![3; MAX_BYTES + 1];
        let update = AgentUpdate {
            version: "0.10.0".into(),
            arch: "arm".into(),
            size: bytes.len(),
            sha256: checksum(&bytes),
        };
        assert!(update.applies_to("0.9.9", "arm"));
        assert!(!update.applies_to("0.10.0+build", "arm"));
        assert!(!update.applies_to("0.11.0", "arm"));
        assert!(!update.applies_to("bad", "arm"));
        assert!(!update.applies_to("0.9.9", "aarch64"));

        let (client, server) = pair(&controller, &agent, agent.pin, controller.pin).await;
        let (mut client, mut server) = (client?, server?);
        let (sent, received) = tokio::join!(
            client.send_agent(&controller, id, &update, &bytes),
            server.receive_agent(id, &update)
        );
        sent?;
        assert_eq!(received?, bytes);

        let other = identity();
        for (signer, job, version) in [
            (&other, id, "0.10.0"),
            (&controller, Uuid::new_v4(), "0.10.0"),
            (&controller, id, "0.10.1"),
        ] {
            let mut changed = update.clone();
            changed.version = version.into();
            let mut signature = Signer::new(MessageDigest::sha256(), &signer.key)?;
            let signed = signature.sign_oneshot_to_vec(&signed_manifest(job, &changed)?)?;
            client.0.send(Message::binary(signed)).await?;
            assert!(server.receive_agent(id, &update).await.is_err());
        }
        let mut signature = Signer::new(MessageDigest::sha256(), &controller.key)?;
        let signed = signature.sign_oneshot_to_vec(&signed_manifest(id, &update)?)?;
        client.0.send(Message::binary(signed)).await?;
        let mut corrupted = bytes;
        corrupted[0] ^= 1;
        let (_, received) = tokio::join!(
            async {
                for chunk in corrupted.chunks(MAX_BYTES) {
                    client
                        .0
                        .send(Message::binary(chunk.to_vec()))
                        .await
                        .unwrap();
                }
            },
            server.receive_agent(id, &update)
        );
        assert!(received.is_err());
        Ok(())
    }
}
