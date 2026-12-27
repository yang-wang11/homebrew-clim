use anyhow::{Context, Result, anyhow, ensure};
use reqwest::{Url, blocking::Client, redirect::Policy};
use std::{collections::BTreeSet, io::Read, time::Duration};
pub trait Transport {
    fn get(&self, url: &str, limit: usize) -> Result<Vec<u8>>;
}

pub struct HttpTransport {
    client: Client,
    hosts: BTreeSet<String>,
}
impl HttpTransport {
    pub fn new(hosts: impl IntoIterator<Item = String>) -> Result<Self> {
        Ok(Self {
            client: Client::builder()
                .timeout(Duration::from_secs(120))
                .connect_timeout(Duration::from_secs(15))
                .redirect(Policy::none())
                .no_proxy()
                .user_agent("clim/0.1.0")
                .build()?,
            hosts: hosts.into_iter().collect(),
        })
    }
    pub fn validate_target(&self, url: &str) -> Result<()> {
        crate::config::validate_url(url)?;
        let parsed = Url::parse(url)?;
        ensure!(
            self.hosts
                .contains(parsed.host_str().context("missing HTTPS host")?),
            "HTTPS host is not trusted; declare trusted_hosts explicitly"
        );
        Ok(())
    }
    pub fn for_config(config: &crate::config::Config) -> Result<Self> {
        let mut hosts = vec![
            "api.github.com",
            "github.com",
            "objects.githubusercontent.com",
            "release-assets.githubusercontent.com",
            "pypi.org",
            "files.pythonhosted.org",
            "registry.npmjs.org",
        ]
        .into_iter()
        .map(String::from)
        .collect::<Vec<_>>();
        hosts.extend(config.trusted_hosts.clone());
        for tool in config.tools.values() {
            if let Some(
                crate::config::Source::Url { url, .. }
                | crate::config::Source::Metadata { url }
                | crate::config::Source::Script { url, .. },
            ) = &tool.source
            {
                hosts.push(
                    Url::parse(url)?
                        .host_str()
                        .context("missing source host")?
                        .to_string(),
                );
            }
        }
        Self::new(hosts)
    }
}
impl Transport for HttpTransport {
    fn get(&self, url: &str, limit: usize) -> Result<Vec<u8>> {
        let mut target = Url::parse(url).context("invalid HTTPS URL")?;
        for _ in 0..6 {
            self.validate_target(target.as_str())?;
            let response = self
                .client
                .get(target.clone())
                .send()
                .map_err(|_| anyhow!("HTTPS request failed (URL omitted)"))?;
            if response.status().is_redirection() {
                let location = response
                    .headers()
                    .get(reqwest::header::LOCATION)
                    .context("redirect is missing location")?
                    .to_str()
                    .context("invalid redirect header")?;
                target = target
                    .join(location)
                    .map_err(|_| anyhow!("invalid redirect target"))?;
                continue;
            }
            ensure!(
                response.status().is_success(),
                "HTTPS request returned status {}",
                response.status()
            );
            if let Some(size) = response.content_length() {
                ensure!(size <= limit as u64, "HTTPS response exceeds size limit");
            }
            let mut bytes = Vec::new();
            response
                .take(limit as u64 + 1)
                .read_to_end(&mut bytes)
                .map_err(|_| anyhow!("HTTPS body read failed"))?;
            ensure!(bytes.len() <= limit, "HTTPS response exceeds size limit");
            return Ok(bytes);
        }
        anyhow::bail!("too many HTTPS redirects")
    }
}
pub fn redacted_url(value: &str) -> String {
    match Url::parse(value) {
        Ok(mut url) => {
            url.set_query(None);
            url.set_fragment(None);
            url.to_string()
        }
        Err(_) => "invalid-url".into(),
    }
}
