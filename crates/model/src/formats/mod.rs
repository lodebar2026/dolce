//! 各源格式的读写。
//!
//! - [`jcxcodec`]：Muse `.jcx` 的字节 ↔ 文本（GBK / BIG5 / UTF-8 / UTF-16）
//! - [`abc`]：ABC 家族（123 / ABC / jcx）
//! - [`capability`]：格式能力表与丢失清单
//! - [`fanqie`]：文本谱
//! - [`targets`]：输出格式表（显示名、扩展名、写出端、落盘编码；识别命令行按它出各格式）

pub mod jcxcodec;
pub mod abc;
pub mod capability;
pub mod fanqie;
#[cfg(feature = "gp")]
pub mod gp;
pub mod jpw;
pub mod jly;
pub mod midi;
pub mod targets;
