use std::collections::HashMap;
use std::time::Duration;

use anyhow::{Context, Result, ensure};
use oci_client::client::{ClientConfig, ClientProtocol};
use oci_client::secrets::RegistryAuth;
use oci_client::{Client, Reference};
use tokio::time::timeout;

const LIMIT: Duration = Duration::from_secs(30);
const UNAVAILABLE: &str =
    "Registry nicht lesbar. Netzwerk, öffentliche Leserechte und Abruflimit prüfen.";

pub(super) struct Registry {
    client: Client,
    tags: HashMap<String, Vec<String>>,
    manifests: HashMap<String, Manifest>,
}

pub(super) struct Manifest {
    pub index: Option<String>,
    pub platform: String,
    pub config: String,
}

impl Manifest {
    // Docker's classic store identifies an image by config, containerd by
    // manifest or index. A change to another platform alone isn't an update.
    pub fn matches(&self, id: &str) -> bool {
        self.platform == id || self.config == id || self.index.as_deref() == Some(id)
    }
}

pub(super) struct Candidates {
    pub regular: String,
    pub major: Option<String>,
}

impl Registry {
    pub fn new<'a>(images: impl Iterator<Item = &'a str>) -> Result<Self> {
        let local = images
            .filter_map(|s| s.parse::<Reference>().ok())
            .map(|r| r.registry().to_owned())
            .filter(|s| matches!(s.split(':').next(), Some("127.0.0.1" | "localhost")))
            .collect();
        let client = Client::try_from(ClientConfig {
            protocol: ClientProtocol::HttpsExcept(local),
            read_timeout: Some(Duration::from_secs(15)),
            connect_timeout: Some(Duration::from_secs(5)),
            ..Default::default()
        })
        .context("Registry-Client nicht verfügbar.")?;
        Ok(Self {
            client,
            tags: HashMap::new(),
            manifests: HashMap::new(),
        })
    }

    pub async fn candidates(&mut self, image: &str) -> Result<Candidates> {
        let reference: Reference = image.parse().context("Image-Name nicht lesbar.")?;
        ensure!(reference.digest().is_none(), "Per Digest festgelegt.");
        let mut candidates = Candidates {
            regular: image.into(),
            major: None,
        };
        let Some((repo, version)) = image
            .rsplit_once(':')
            .and_then(|(repo, tag)| Some((repo, Version::parse(tag)?)))
        else {
            // Pull floating tags in place, including the implicit :latest.
            return Ok(candidates);
        };
        if !self.tags.contains_key(repo) {
            let response = timeout(
                LIMIT,
                self.client
                    .list_tags(&reference, &RegistryAuth::Anonymous, None, None),
            )
            .await
            .context(UNAVAILABLE)?
            .context(UNAVAILABLE)?;
            self.tags.insert(repo.into(), response.tags);
        }
        let (regular, major) = version.newer(&self.tags[repo]);
        if let Some(tag) = regular {
            candidates.regular = format!("{repo}:{tag}");
        }
        candidates.major = major.map(|tag| format!("{repo}:{tag}"));
        Ok(candidates)
    }

    pub async fn manifest(&mut self, image: &str) -> Result<&Manifest> {
        if !self.manifests.contains_key(image) {
            let reference = image.parse().context("Image-Name nicht lesbar.")?;
            let (manifest, platform, index) = timeout(
                LIMIT,
                self.client
                    .pull_image_manifest_and_list_digest(&reference, &RegistryAuth::Anonymous),
            )
            .await
            .context(UNAVAILABLE)?
            .context(UNAVAILABLE)?;
            self.manifests.insert(
                image.into(),
                Manifest {
                    platform,
                    index,
                    config: manifest.config.digest,
                },
            );
        }
        Ok(&self.manifests[image])
    }
}

struct Version<'a> {
    prefix: bool,
    parts: [u32; 3],
    precision: usize,
    suffix: &'a str,
}

impl<'a> Version<'a> {
    fn parse(tag: &'a str) -> Option<Self> {
        let prefix = tag.starts_with('v');
        let tag = tag.strip_prefix('v').unwrap_or(tag);
        let (numbers, suffix) = tag.split_once('-').unwrap_or((tag, ""));
        let mut parts = [0; 3];
        let mut precision = 0;
        for n in numbers.split('.') {
            if !n.as_bytes().first()?.is_ascii_digit() || (n.len() > 1 && n.starts_with('0')) {
                return None;
            }
            *parts.get_mut(precision)? = n.parse().ok()?;
            precision += 1;
        }
        Some(Self {
            prefix,
            parts,
            precision,
            suffix,
        })
    }

    fn newer<'b>(&self, tags: &'b [String]) -> (Option<&'b str>, Option<&'b str>) {
        let mut regular = None;
        let mut major = None;
        for tag in tags {
            let Some(v) = Version::parse(tag) else {
                continue;
            };
            if self.prefix != v.prefix
                || self.suffix != v.suffix
                || self.precision != v.precision
                || v.parts <= self.parts
            {
                continue;
            }
            let slot = if v.parts[0] == self.parts[0] {
                &mut regular
            } else {
                &mut major
            };
            // Prefer the nearest newer major, then its highest minor/patch.
            let rank = (std::cmp::Reverse(v.parts[0]), v.parts);
            if slot.is_none_or(|(best, _)| rank > best) {
                *slot = Some((rank, tag.as_str()));
            }
        }
        (regular.map(|(_, tag)| tag), major.map(|(_, tag)| tag))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn respects_tag_family_precision_and_major_boundaries() {
        let tags = [
            "v1.9.4",
            "v1.9.12",
            "v1.10.0",
            "v2.0.3",
            "v2.1.0",
            "v3.0.0",
            "v1.99",
            "1.20.1",
            "v1.20.1-rc1",
            "v1.11.0-alpine",
            "v1.10.2-alpine",
            "v1.11.0-alpine3.22",
            "v1.08.010",
            "stable",
            "latest",
        ]
        .map(str::to_owned);
        assert_eq!(
            Version::parse("v1.9.3").unwrap().newer(&tags),
            (Some("v1.10.0"), Some("v2.1.0"))
        );
        assert_eq!(
            Version::parse("v1.9.3-alpine").unwrap().newer(&tags),
            (Some("v1.11.0-alpine"), None)
        );
        assert_eq!(Version::parse("1.20.1").unwrap().newer(&tags), (None, None));
        for tag in [
            "stable", "latest", "main", "5000/web", "1.2.3.4", "v1.02", "1a",
        ] {
            assert!(Version::parse(tag).is_none());
        }
    }
}
