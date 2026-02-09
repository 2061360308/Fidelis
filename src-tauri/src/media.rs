use anyhow::{anyhow, Context, Result};
use chacha20::cipher::{KeyIvInit, StreamCipher, StreamCipherSeek};
use chacha20::ChaCha20;
use rmp_serde::{from_slice, to_vec_named};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use tempfile::Builder as TempFileBuilder;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MediaMetadataCover {
	pub mt: String,
	pub d: Vec<u8>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MediaMetadata {
	pub d: Option<String>,
	pub br: Option<String>,
	pub s: Option<String>,
	pub w: Option<i64>,
	pub h: Option<i64>,
	pub vc: Option<String>,
	pub t: String,
	pub g: Option<String>,
	pub tg: Option<String>,
	pub c: Option<MediaMetadataCover>,
	pub dsc: Option<String>,
}

fn chacha20_apply_keystream(data: &mut [u8], start_offset: u64, key: &[u8; 32], nonce16: &[u8; 16]) {
	// Python 端使用 cryptography.algorithms.ChaCha20(key, nonce16) (nonce=16字节)
	// 等价为 IETF 结构：前4字节(counter, little-endian) + 后12字节(nonce)
	// 并通过 update(b"\x00" * start_offset) 来跳过字节。
	// 这里等价实现：seek 到 (counter*64 + start_offset) 字节。
	let counter = u32::from_le_bytes([nonce16[0], nonce16[1], nonce16[2], nonce16[3]]) as u64;
	let initial_pos = counter * 64;

	let mut nonce12 = [0u8; 12];
	nonce12.copy_from_slice(&nonce16[4..16]);

	let mut cipher = ChaCha20::new(key.into(), (&nonce12).into());
	cipher.seek(initial_pos + start_offset);
	cipher.apply_keystream(data);
}

pub fn encrypt_bytes(data: &[u8], start_offset: u64, key: &[u8; 32], nonce16: &[u8; 16]) -> Vec<u8> {
	let mut out = data.to_vec();
	chacha20_apply_keystream(&mut out, start_offset, key, nonce16);
	out
}

pub fn decrypt_bytes(data: &[u8], start_offset: u64, key: &[u8; 32], nonce16: &[u8; 16]) -> Vec<u8> {
	// ChaCha20 是对称流密码，加解密相同
	encrypt_bytes(data, start_offset, key, nonce16)
}

pub fn encrypt_file(input_path: &Path, output_path: &Path, key: &[u8; 32], nonce16: &[u8; 16]) -> Result<()> {
	let mut fin = File::open(input_path).with_context(|| format!("open input: {}", input_path.display()))?;
	let mut fout = File::create(output_path).with_context(|| format!("create output: {}", output_path.display()))?;

	let mut offset: u64 = 0;
	let mut buf = vec![0u8; 1024 * 1024];
	loop {
		let n = fin.read(&mut buf)?;
		if n == 0 {
			break;
		}
		let enc = encrypt_bytes(&buf[..n], offset, key, nonce16);
		fout.write_all(&enc)?;
		offset += n as u64;
	}
	Ok(())
}

#[derive(Debug, Clone)]
pub struct DataPackage {
	pub file_path: PathBuf,
	pub key: [u8; 32],
	pub nonce: [u8; 16],
	file_size_cache: Option<u64>,
	p2_offset_cache: Option<u64>,
	metadata_cache: Option<MediaMetadata>,
}

impl DataPackage {
	pub fn new(file_path: PathBuf, key: [u8; 32], nonce: [u8; 16]) -> Self {
		Self {
			file_path,
			key,
			nonce,
			file_size_cache: None,
			p2_offset_cache: None,
			metadata_cache: None,
		}
	}

	pub fn filesize(&mut self) -> Result<u64> {
		if let Some(sz) = self.file_size_cache {
			return Ok(sz);
		}
		let sz = std::fs::metadata(&self.file_path)?.len();
		self.file_size_cache = Some(sz);
		Ok(sz)
	}

	pub fn p2_offset(&mut self) -> Result<u64> {
		if let Some(off) = self.p2_offset_cache {
			return Ok(off);
		}
		let mut f = File::open(&self.file_path)?;
		let mut buf = [0u8; 8];
		f.read_exact(&mut buf)?;
		let p1_size = u64::from_be_bytes(buf);
		let off = 8 + p1_size;
		self.p2_offset_cache = Some(off);
		Ok(off)
	}

	pub fn metadata(&mut self) -> Result<MediaMetadata> {
		if let Some(m) = self.metadata_cache.clone() {
			return Ok(m);
		}
		let mut f = File::open(&self.file_path)?;
		let mut buf = [0u8; 8];
		f.read_exact(&mut buf)?;
		let p1_size = u64::from_be_bytes(buf) as usize;
		let mut enc_p1 = vec![0u8; p1_size];
		f.read_exact(&mut enc_p1)?;
		let dec = decrypt_bytes(&enc_p1, 0, &self.key, &self.nonce);
		let meta: MediaMetadata = from_slice(&dec).context("msgpack decode metadata")?;
		self.metadata_cache = Some(meta.clone());
		Ok(meta)
	}

	pub fn update_metadata(&mut self, new_metadata: MediaMetadata) -> Result<()> {
		let old = self.metadata()?;

		let mut meta = new_metadata.clone();
		if meta.d.is_none() {
			meta.d = old.d.clone();
		}
		if meta.br.is_none() {
			meta.br = old.br.clone();
		}
		if meta.s.is_none() {
			meta.s = old.s.clone();
		}
		if meta.w.is_none() {
			meta.w = old.w;
		}
		if meta.h.is_none() {
			meta.h = old.h;
		}
		if meta.vc.is_none() {
			meta.vc = old.vc.clone();
		}
		if meta.t.is_empty() {
			meta.t = old.t.clone();
		}
		if meta.g.is_none() {
			meta.g = old.g.clone();
		}
		if meta.tg.is_none() {
			meta.tg = old.tg.clone();
		}
		if meta.c.is_none() {
			meta.c = old.c.clone();
		}
		if meta.dsc.is_none() {
			meta.dsc = old.dsc.clone();
		}

		let p1 = to_vec_named(&meta).context("msgpack encode metadata")?;
		let p1 = encrypt_bytes(&p1, 0, &self.key, &self.nonce);
		let p1_size = p1.len() as u64;

		let tmp_path = self.file_path.with_extension("dat.tmp");
		{
			let mut newf = File::create(&tmp_path)?;
			let mut bakf = File::open(&self.file_path)?;
			newf.write_all(&p1_size.to_be_bytes())?;
			newf.write_all(&p1)?;

			let p2_off = self.p2_offset()?;
			bakf.seek(SeekFrom::Start(p2_off))?;
			let mut buf = vec![0u8; 1024 * 1024];
			loop {
				let n = bakf.read(&mut buf)?;
				if n == 0 {
					break;
				}
				newf.write_all(&buf[..n])?;
			}
		}

		// 近似 os.replace：Windows rename 不一定覆盖
		let _ = std::fs::remove_file(&self.file_path);
		std::fs::rename(&tmp_path, &self.file_path)?;

		self.metadata_cache = Some(meta);
		self.p2_offset_cache = None;
		self.file_size_cache = None;
		Ok(())
	}

	pub fn create(
		in_path: &Path,
		save_dir: &Path,
		key: [u8; 32],
		nonce: [u8; 16],
		meta_input: Option<MediaMetadata>,
		ffmpeg_bin_dir: Option<&Path>,
	) -> Result<Self> {
		// 1) probe metadata
		let (format_info, video_stream, cover) = crate::ffmpeg::probe_metadata(in_path, ffmpeg_bin_dir)?;

		// 2) fill metadata like python
		let mut meta = meta_input.unwrap_or(MediaMetadata {
			d: None,
			br: None,
			s: None,
			w: None,
			h: None,
			vc: None,
			t: "".to_string(),
			g: None,
			tg: None,
			c: None,
			dsc: None,
		});

		if meta.d.is_none() {
			meta.d = format_info.get("duration").and_then(|v| v.as_str()).map(|s| s.to_string());
		}
		if meta.br.is_none() {
			meta.br = format_info.get("bit_rate").and_then(|v| v.as_str()).map(|s| s.to_string());
		}
		if meta.s.is_none() {
			meta.s = format_info.get("size").and_then(|v| v.as_str()).map(|s| s.to_string());
		}
		if meta.w.is_none() {
			meta.w = video_stream.as_ref().and_then(|vs| vs.get("width")).and_then(|v| v.as_i64());
		}
		if meta.h.is_none() {
			meta.h = video_stream.as_ref().and_then(|vs| vs.get("height")).and_then(|v| v.as_i64());
		}
		if meta.vc.is_none() {
			meta.vc = video_stream
				.as_ref()
				.and_then(|vs| vs.get("codec_name"))
				.and_then(|v| v.as_str())
				.map(|s| s.to_string());
		}
		if meta.t.is_empty() {
			meta.t = format_info
				.get("tags")
				.and_then(|t| t.get("title"))
				.and_then(|v| v.as_str())
				.unwrap_or("")
				.to_string();
		}
		if meta.t.is_empty() {
			return Err(anyhow!("必须提供标题title，且视频文件中未找到！"));
		}
		if meta.dsc.is_none() {
			meta.dsc = format_info
				.get("tags")
				.and_then(|t| t.get("description"))
				.and_then(|v| v.as_str())
				.map(|s| s.to_string());
		}
		if meta.g.is_none() {
			meta.g = format_info
				.get("tags")
				.and_then(|t| t.get("genre"))
				.and_then(|v| v.as_str())
				.map(|s| s.to_string());
		}
		if meta.c.is_none() {
			meta.c = cover;
		}

		// 3) pack+encrypt p1
		let p1 = to_vec_named(&meta).context("msgpack encode metadata")?;
		let p1 = encrypt_bytes(&p1, 0, &key, &nonce);

		// 4) clear mp4 metadata + encrypt p2
		let clear_tmp = TempFileBuilder::new().suffix(".mp4").tempfile()?;
		let clear_path = clear_tmp.path().to_path_buf();
		let p2_tmp = TempFileBuilder::new().suffix(".dat").tempfile()?;
		let p2_path = p2_tmp.path().to_path_buf();

		crate::ffmpeg::clear_metadata(in_path, &clear_path, ffmpeg_bin_dir)?;
		encrypt_file(&clear_path, &p2_path, &key, &nonce)?;

		// 5) final package name by sha256(p1)
		let mut hasher = Sha256::new();
		hasher.update(&p1);
		let hash_hex = hex::encode(hasher.finalize());
		let name = format!("{}.dat", &hash_hex[..16]);

		std::fs::create_dir_all(save_dir)?;
		let save_path = save_dir.join(name);

		let p1_size = p1.len() as u64;
		{
			let mut out = File::create(&save_path)?;
			out.write_all(&p1_size.to_be_bytes())?;
			out.write_all(&p1)?;

			let mut p2f = File::open(&p2_path)?;
			let mut buf = vec![0u8; 1024 * 1024];
			loop {
				let n = p2f.read(&mut buf)?;
				if n == 0 {
					break;
				}
				out.write_all(&buf[..n])?;
			}
		}

		Ok(Self::new(save_path, key, nonce))
	}
}

#[derive(Debug, Clone)]
pub struct Media(pub DataPackage);

impl Media {
	pub fn new(file_path: PathBuf, key: [u8; 32], nonce: [u8; 16]) -> Self {
		Self(DataPackage::new(file_path, key, nonce))
	}

	pub fn get_chunk(&mut self, start: u64, chunk_size: usize) -> Result<Vec<u8>> {
		let mut f = File::open(&self.0.file_path)?;
		let off = self.0.p2_offset()? + start;
		f.seek(SeekFrom::Start(off))?;
		let mut enc = vec![0u8; chunk_size];
		let n = f.read(&mut enc)?;
		enc.truncate(n);
		Ok(decrypt_bytes(&enc, start, &self.0.key, &self.0.nonce))
	}

	pub fn size(&mut self) -> Result<u64> {
		Ok(self.0.filesize()? - self.0.p2_offset()?)
	}
}