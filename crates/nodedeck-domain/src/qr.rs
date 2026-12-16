//! 纯 Rust 离线二维码矩阵编码器（基于 MIT qrcode crate，替代 343 行手写 JS）

use qrcode::{Color, EcLevel, QrCode};

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QrMatrix {
    pub width: usize,
    pub modules: Vec<bool>,
}

/// 将任意 UTF-8 节点分享链接离线编码为布尔模块矩阵（零外网依赖）
pub fn encode_qr(text: &str) -> Result<QrMatrix, String> {
    if text.trim().is_empty() {
        return Err("二维码内容不能为空".into());
    }
    let code = QrCode::with_error_correction_level(text.as_bytes(), EcLevel::L)
        .map_err(|e| format!("超出离线二维码容量限制：{e}"))?;
    let width = code.width();
    let modules = code
        .into_colors()
        .into_iter()
        .map(|c| c == Color::Dark)
        .collect();
    Ok(QrMatrix { width, modules })
}
