//! 极简 WebDAV 客户端（GET / PUT / MKCOL / PROPFIND / DELETE）。
//!
//! 只实现本应用所需的最小方法集，依赖 `reqwest` 的 HTTP 能力。
//! 认证使用 Basic Auth（WebDAV 最常用）。
//! 支持 `insecure`（跳过 TLS 证书校验，适配局域网自签名证书）。

use reqwest::{Client, Method, StatusCode};
use std::time::Duration;

use crate::models::WebdavConfig;

pub struct WebdavClient {
    client: Client,
    /// 规范化后的根地址（以 / 结尾）
    base: String,
    username: String,
    password: String,
}

/// 把 reqwest 底层错误翻译成对用户可读、可诊断的信息
fn explain(e: &reqwest::Error) -> String {
    if e.is_connect() {
        "连接失败：无法连接到服务器（地址/端口错误，或服务器未启动）。".into()
    } else if e.is_timeout() {
        "请求超时：服务器无响应（可能被防火墙拦截，或地址可达但服务慢）。".into()
    } else {
        // 证书错误等
        let msg = e.to_string();
        if msg.contains("certificate") || msg.contains("SSL") || msg.contains("TLS") || msg.contains("InvalidCertificate") {
            "TLS 证书校验失败：服务器使用了不受信任的证书（常见于局域网自签名 https）。请在设置里勾选“跳过证书校验”。".into()
        } else if e.is_builder() {
            format!("客户端构建失败：{msg}")
        } else if e.is_body() {
            format!("响应读取失败：{msg}")
        } else {
            format!("网络错误：{msg}")
        }
    }
}

impl WebdavClient {
    pub fn new(cfg: &WebdavConfig) -> Result<Self, String> {
        if cfg.url.trim().is_empty() {
            return Err("未配置 WebDAV 地址".into());
        }

        let mut builder = Client::builder().timeout(Duration::from_secs(30));

        // 跳过 TLS 证书校验（局域网自签名 https）
        if cfg.insecure {
            builder = builder.danger_accept_invalid_certs(true);
        }

        let client = builder.build().map_err(|e| format!("创建 HTTP 客户端失败: {e}"))?;

        // 组装 base：url + dir，确保以 / 结尾
        let mut base = cfg.url.trim_end_matches('/').to_string();
        if !cfg.dir.trim().is_empty() {
            base.push('/');
            base.push_str(cfg.dir.trim_matches('/'));
        }
        base.push('/');

        Ok(Self {
            client,
            base,
            username: cfg.username.clone(),
            password: cfg.password.clone(),
        })
    }

    fn url(&self, rel: &str) -> String {
        format!("{}{}", self.base, rel.trim_start_matches('/'))
    }

    /// GET 文本文件；404 返回 None
    pub async fn get_text(&self, rel: &str) -> Result<Option<String>, String> {
        let resp = self
            .client
            .get(self.url(rel))
            .basic_auth(&self.username, Some(&self.password))
            .send()
            .await
            .map_err(|e| format!("GET {rel} {}", explain(&e)))?;

        if resp.status() == StatusCode::NOT_FOUND {
            return Ok(None);
        }
        if !resp.status().is_success() {
            return Err(format!("GET {rel} 返回 {}", resp.status()));
        }
        resp.text().await.map(Some).map_err(|e| e.to_string())
    }

    /// PUT 文本文件（自动创建父集合由调用方保证）
    pub async fn put_text(&self, rel: &str, content: &str) -> Result<(), String> {
        let resp = self
            .client
            .put(self.url(rel))
            .basic_auth(&self.username, Some(&self.password))
            .header("Content-Type", "application/json; charset=utf-8")
            .body(content.to_string())
            .send()
            .await
            .map_err(|e| format!("PUT {rel} {}", explain(&e)))?;

        if resp.status().is_success() || resp.status() == StatusCode::NO_CONTENT {
            Ok(())
        } else {
            Err(format!("PUT {rel} 返回 {}", resp.status()))
        }
    }

    /// 创建集合（目录）。
    ///
    /// 兼容性处理：
    /// - 集合 URL 补结尾斜杠（多数服务端要求，否则返回 409）
    /// - 405（已存在）/ 409 时用 PROPFIND 确认，确实存在就算成功
    pub async fn mkcol(&self, rel: &str) -> Result<(), String> {
        let mut path = self.url(rel);
        if !path.ends_with('/') {
            path.push('/');
        }

        let resp = self
            .client
            .request(Method::from_bytes(b"MKCOL").unwrap(), &path)
            .basic_auth(&self.username, Some(&self.password))
            .send()
            .await
            .map_err(|e| format!("MKCOL {rel} {}", explain(&e)))?;

        let status = resp.status();
        if status.is_success() {
            return Ok(());
        }

        // 405 = 已是集合；409 = 某些服务端对已存在返回冲突。都用 PROPFIND 确认
        if status == StatusCode::METHOD_NOT_ALLOWED || status == StatusCode::CONFLICT {
            if self.exists(rel).await? {
                return Ok(());
            }
            return Err(format!(
                "MKCOL {rel} 返回 {status}（目录不存在且服务器拒绝创建，请检查账号是否有写权限，或父目录是否正确）"
            ));
        }

        Err(format!("MKCOL {rel} 返回 {status}"))
    }

    /// 判断集合是否存在（PROPFIND Depth: 0）
    pub async fn exists(&self, rel: &str) -> Result<bool, String> {
        let mut path = self.url(rel);
        if !path.ends_with('/') {
            path.push('/');
        }
        let resp = self
            .client
            .request(Method::from_bytes(b"PROPFIND").unwrap(), &path)
            .basic_auth(&self.username, Some(&self.password))
            .header("Depth", "0")
            .send()
            .await
            .map_err(|e| format!("PROPFIND {rel} {}", explain(&e)))?;

        Ok(resp.status().is_success() || resp.status() == StatusCode::MULTI_STATUS)
    }

    /// PROPFIND 列出目录下文件
    pub async fn list(&self, rel: &str) -> Result<Vec<String>, String> {
        let body = r#"<?xml version="1.0" encoding="utf-8" ?>
<D:propfind xmlns:D="DAV:">
  <D:prop>
    <D:getlastmodified/>
    <D:getcontentlength/>
  </D:prop>
</D:propfind>"#;

        let resp = self
            .client
            .request(Method::from_bytes(b"PROPFIND").unwrap(), self.url(rel))
            .basic_auth(&self.username, Some(&self.password))
            .header("Depth", "1")
            .header("Content-Type", "application/xml; charset=utf-8")
            .body(body)
            .send()
            .await
            .map_err(|e| format!("PROPFIND {rel} {}", explain(&e)))?;

        // 目录尚不存在时返回空列表（首次同步/切换数据目录的常见情况）
        if resp.status() == StatusCode::NOT_FOUND {
            return Ok(Vec::new());
        }
        if !resp.status().is_success() && resp.status() != StatusCode::MULTI_STATUS {
            return Err(format!("PROPFIND {rel} 返回 {}", resp.status()));
        }
        let text = resp.text().await.map_err(|e| e.to_string())?;
        Ok(parse_propfind(&text))
    }
}

/// 简单解析 PROPFIND 响应的 <D:href>，返回文件名列表（去掉自身）
fn parse_propfind(xml: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = xml;
    // 兼容不同前缀，匹配 :href
    while let Some(start) = rest.find(":href>") {
        let after = &rest[start + 6..];
        if let Some(end) = after.find("</") {
            let href = after[..end].trim();
            let name = href.trim_end_matches('/').rsplit('/').next().unwrap_or("");
            if !name.is_empty() {
                out.push(name.to_string());
            }
            rest = &after[end..];
        } else {
            break;
        }
    }
    // 去掉第一个（通常是目录自身）
    if out.len() > 1 {
        out.remove(0);
    }
    out
}