// Tauri v2 自定义协议响应工具
// 兼容 wry::http::Response
use std::collections::HashMap;

pub struct ProtocolResponse {
    pub status: u16,
    pub headers: HashMap<String, String>,
    pub body: Vec<u8>,
    pub mimetype: Option<String>,
}

impl ProtocolResponse {
    pub fn new(status: u16, body: Vec<u8>) -> Self {
        Self {
            status,
            headers: HashMap::new(),
            body,
            mimetype: None,
        }
    }
    pub fn mimetype(mut self, mt: &str) -> Self {
        self.mimetype = Some(mt.to_string());
        self
    }
    pub fn header(mut self, k: &str, v: &str) -> Self {
        self.headers.insert(k.to_string(), v.to_string());
        self
    }
}

// Tauri v2 register_uri_scheme_protocol handler 直接返回 ProtocolResponse
// 详见 https://tauri.app/v2/api/js/tauri/#registerurischemeprotocol
// 以及 https://github.com/tauri-apps/tauri/discussions/8572
