from shutil import copyfile
from typing import TypedDict, Optional, Dict, List
import msgpack
import os
from tools.ffmpeg import probeMetadata, clearMetadata
from tools.temp import NamedTemporaryFile
from contextlib import ExitStack, suppress
from tools.filecrypto import encryptFile, encryptBytes, decryptBytes
import copy
import hashlib

class MediaMetadataCover(TypedDict):
    mt: str  # 封面图片的MIME类型，如 "image/jpeg"
    d: bytes  # 封面图片的二进制数据


class MediaMetadata(TypedDict):
    d: Optional[str]  # 时长（秒，字符串类型）
    br: Optional[str]  # 码率（bps，字符串类型）
    s: Optional[str]  # 文件大小（字节，字符串类型）
    w: Optional[int]  # 视频宽度
    h: Optional[int]  # 视频高度
    vc: Optional[str]  # 视频编码格式
    t: str  # 标题
    g: Optional[str]  # 类型分类 逗号','分割
    tg: Optional[str]  # 风格标签列表 逗号','分割
    c: Optional[MediaMetadataCover]  # 封面信息
    dsc: Optional[str]  # 额外描述信息


def write_metadata_file(metadata: MediaMetadata, file_path: str) -> None:
    """
    将 MediaMetadata 字典写入二进制文件（msgpack 格式）
    """
    with open(file_path, "wb") as f:
        packed = msgpack.packb(metadata, use_bin_type=True)
        f.write(packed)


def read_metadata_file(file_path: str) -> MediaMetadata:
    """
    从二进制文件读取 MediaMetadata 字典（msgpack 格式）
    """
    with open(file_path, "rb") as f:
        packed = f.read()
        metadata = msgpack.unpackb(packed, raw=False)
        return metadata


class DataPackage:
    def __init__(self, file_path: str, key: bytes, nonce: bytes):
        self.file_path = file_path
        self.key = key
        self.nonce = nonce
        self._file_size = None
        self._metadata = None  # 延迟加载的元数据
        self._p2_offset = None  # 延迟计算的p2偏移量

    @staticmethod
    def create(
        file_path: str,
        save_dir: str,
        key: bytes,
        nonce: bytes,
        mediaMetadata: MediaMetadata = None,
    ) -> "DataPackage":
        """
        创建数据包文件，包含加密的媒体文件和加密后的元数据文件。
        1. 整理mediaMetadata，缺失项自动从视频提取，title必须有，否则报错。
        2. 精简mp4内容，去除cover等大附件，生成p2。
        3. 生成p1（信息文件），并加密。
        4. 返回DataPackage实例。
        """

        # 1. 整理mediaMetadata
        format_info, video_stream, cover = probeMetadata(file_path)

        # 自动补全元数据
        meta = copy.deepcopy(mediaMetadata) if mediaMetadata else {}
        if not meta.get("d"):
            meta["d"] = format_info.get("duration")
        if not meta.get("br"):
            meta["br"] = format_info.get("bit_rate")
        if not meta.get("s"):
            meta["s"] = format_info.get("size")
        if not meta.get("w") and video_stream:
            meta["w"] = video_stream.get("width")
        if not meta.get("h") and video_stream:
            meta["h"] = video_stream.get("height")
        if not meta.get("vc") and video_stream:
            meta["vc"] = video_stream.get("codec_name")
        if not meta.get("t"):
            # 尝试从tags里找title
            tags = format_info.get("tags", {})
            meta["t"] = tags.get("title")
        if not meta.get("t"):
            raise ValueError("必须提供标题title，且视频文件中未找到！")
        if not meta.get("dsc"):
            tags = format_info.get("tags", {})
            meta["dsc"] = tags.get("description")
        if not meta.get("g"):
            tags = format_info.get("tags", {})
            genre = tags.get("genre")
            if genre:
                meta["g"] = genre
        if not meta.get("c") and cover:
            meta["c"] = cover
        
        
        # 打包meta信息
        p1 = msgpack.packb(meta, use_bin_type=True)
        # 加密p1
        p1 = encryptBytes(p1, 0, key, nonce)
        
        try:
            # 处理视频文件
        
            clear_path = None  # 精简后的临时文件路径
            p2_path = None  # 加密后的视频临时文件路径
        
            with ExitStack() as stack:
                # 1. 精简mp4内容，去除cover等大附件，生成p2。
                clear_path = stack.enter_context(NamedTemporaryFile(delete=False, suffix=".mp4")).name
                p2_path = stack.enter_context(NamedTemporaryFile(delete=False, suffix=".dat")).name
        
            clearMetadata(file_path, clear_path)
            # 2. 加密生成p2
            encryptFile(clear_path, p2_path, key, nonce)
        
            # 3. 生成最终数据包
            # 计算p1的hash值
            p1_hash = hashlib.sha256(p1).hexdigest()
            if not os.path.exists(save_dir):
                os.makedirs(save_dir)
            save_path = os.path.join(save_dir, f"{p1_hash[:16]}.dat")
            
            p1_size = len(p1)
            with open(save_path, "wb") as outf, open(p2_path, "rb") as p2f:
                # 写入p1大小（8字节大端整数）
                outf.write(p1_size.to_bytes(8, byteorder="big"))
                # 写入p1内容
                outf.write(p1)
                # 分块写入p2内容，避免大文件占用过多内存
                chunk_size = 1024 * 1024
                while True:
                    chunk = p2f.read(chunk_size)
                    if not chunk:
                        break
                    outf.write(chunk)
        
            return DataPackage(save_path, key, nonce)
        finally:
            with suppress(FileNotFoundError):
                if clear_path:
                    os.remove(clear_path)
                if p2_path:
                    os.remove(p2_path)
    
    @property
    def filesize(self) -> int:
        """
        返回数据包文件大小
        """
        if self._file_size is not None:
            return self._file_size
        self._file_size = os.path.getsize(self.file_path)
        return self._file_size
    
    @property
    def p2_offset(self) -> int:
        """
        计算并返回p2在文件中的偏移量
        """
        if self._p2_offset is not None:
            return self._p2_offset
        
        with open(self.file_path, 'rb') as f:
            # 读取p1大小
            p1_size_bytes = f.read(8)
            p1_size = int.from_bytes(p1_size_bytes, byteorder='big')
            self._p2_offset = 8 + p1_size
            return self._p2_offset
    
    @property
    def metadata(self) -> MediaMetadata:
        """
        延迟加载并返回元数据
        """
        if self._metadata is not None:
            return self._metadata
        
        with open(self.file_path, 'rb') as f:
            # 读取p1大小
            p1_size_bytes = f.read(8)
            p1_size = int.from_bytes(p1_size_bytes, byteorder='big')
            # 读取加密的p1内容
            enc_p1 = f.read(p1_size)
            # 解密p1
            dec_p1 = decryptBytes(enc_p1, 0, self.key, self.nonce)
            # 解析元数据
            self._metadata = msgpack.unpackb(dec_p1, raw=False)
            return self._metadata
    
    def update_metadata(self, new_metadata: MediaMetadata) -> None:
        """
        更新元数据，并写回数据包文件
        """
        # 重新打包新的p1
        meta = copy.deepcopy(new_metadata) if new_metadata else {}
        for k in ["d", "br", "s", "w", "h", "vc", "t", "g", "tg", "c", "dsc"]:
            if k not in meta:
                # 保持原有值
                meta[k] = self.metadata.get(k)
        p1 = msgpack.packb(meta, use_bin_type=True)
        p1 = encryptBytes(p1, 0, self.key, self.nonce)
        p1_size = len(p1)
        
        temp_path = None
        
        try:
        
            # 创建临时文件
            with NamedTemporaryFile(delete=False, suffix=".bat") as tempf:
                temp_path = tempf.name
        
            # 同时打开新旧文件，确保写入成功后删除备份
            with open(temp_path, 'wb') as newf, open(self.file_path, 'rb') as bakf:
                # 写入p1大小（8字节大端整数）
                newf.write(p1_size.to_bytes(8, byteorder='big'))
                # 写入新的p1内容
                newf.write(p1)
                # 复制旧文件的p2内容
                bakf.seek(self.p2_offset)  # 跳过旧的p1内容
                chunk_size = 1024 * 1024
                while True:
                    chunk = bakf.read(chunk_size)
                    if not chunk:
                        break
                    newf.write(chunk)
        
            # 替换旧文件
            os.replace(temp_path, self.file_path)

            # 更新缓存的元数据
            self._metadata = new_metadata
            self._p2_offset = None  # 重置p2偏移量缓存
            self._file_size = None  # 重置文件大小缓存
        finally:
            with suppress(FileNotFoundError):
                if temp_path:
                    os.remove(temp_path)

class Media(DataPackage):
    def get_chunk(self, start: int, chunk_size: int) -> bytes:
        """
        获取加密文件指定区间的解密数据
        """
        with open(self.file_path, 'rb') as f:
            # 跳过p1部分
            f.seek(self.p2_offset + start)
            enc_data = f.read(chunk_size)
        return decryptBytes(enc_data, start, self.key, self.nonce)
    
    @property
    def size(self) -> int:
        """
        返回媒体文件大小
        """
        return self.filesize - self.p2_offset