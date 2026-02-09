// ProtocolResponse 转 wry::http::Response
use crate::custom_protocol::ProtocolResponse;
use std::convert::From;
use wry::http::{Response, response::Builder};

impl From<ProtocolResponse> for Response<Vec<u8>> {
    fn from(resp: ProtocolResponse) -> Self {
        let mut builder = Builder::new().status(resp.status);
        if let Some(mt) = resp.mimetype {
            builder = builder.header("Content-Type", mt);
        }
        for (k, v) in resp.headers.iter() {
            builder = builder.header(k, v);
        }
        builder.body(resp.body).unwrap_or_else(|_| Response::new(Vec::new()))
    }
}
