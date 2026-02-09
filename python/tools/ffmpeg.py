import os

ffmpeg_dir = os.path.join(os.path.dirname(__file__), "..", "ffmpeg_essentials", "bin")
os.environ["PATH"] = ffmpeg_dir + os.pathsep + os.environ.get("PATH", "")

import ffmpeg
from typing import TypedDict, Optional, Dict
from .temp import NamedTemporaryFile


class MediaMetadataTags(TypedDict, total=False):
    title: Optional[str]  # 标题
    artist: Optional[str]  # 艺术家/作者
    album: Optional[str]  # 专辑
    genre: Optional[str]  # 类型/风格
    comment: Optional[str]  # 注释
    year: Optional[str]  # 年份
    description: Optional[str]  # 描述


def faststart(in_path: str, out_path: str) -> bool:
    """将mp4文件转为faststart格式。"""
    try:
        (
            ffmpeg.input(in_path)
            .output(out_path, c="copy", movflags="faststart")
            .overwrite_output()
            .run(quiet=True)
        )
        return True
    except ffmpeg.Error as e:
        # 清理写出文件，如果有的话
        if os.path.exists(out_path):
            os.remove(out_path)
        return False


def probeMetadata(in_path) -> tuple[Dict, Optional[Dict], Optional[Dict]]:
    """探测媒体文件元数据，返回(format_info, video_stream, cover)。"""
    probe = ffmpeg.probe(in_path)
    format_info = probe.get("format", {})
    video_stream = next(
        (s for s in probe["streams"] if s["codec_type"] == "video"), None
    )
    # 提取cover（attachment）
    cover_stream = next(
        (s for s in probe["streams"] if s.get("codec_type") == "attachment"), None
    )
    cover = None
    if cover_stream:
        # 提取封面二进制数据
        cover_path = None
        for tag in ("filename", "file_name"):
            if tag in cover_stream:
                cover_path = cover_stream[tag]
                break
        if cover_path and os.path.exists(cover_path):
            with open(cover_path, "rb") as cf:
                cover_data = cf.read()
            cover = {
                "mt": cover_stream.get("mimetype", "image/jpeg"),
                "d": cover_data,
            }
    return (format_info, video_stream, cover)


def clearMetadata(in_path: str, out_path: str) -> None:
    """清理视频数据，精简视频文件"""
    try:
        (
            ffmpeg.input(in_path)
            .output(
                out_path,
                c="copy",
                movflags="faststart",
                map_metadata=-1,
            )
            .overwrite_output()
            .run(quiet=True)
        )
    except ffmpeg.Error as e:
        print("ffmpeg stderr:", e.stderr.decode("utf-8", errors="ignore"))
        raise RuntimeError("清理元数据时出错") from e


def editMetadata(in_path: str, out_path: str, **kwargs) -> bool:
    """编辑元数据，支持常见字段如title/artist/album/genre/comment/year/description/copyright。"""
    meta_args = []
    for k, v in kwargs.items():
        if v is not None:
            meta_args += ["-metadata", f"{k}={v}"]
    try:
        (
            ffmpeg.input(in_path)
            .output(
                out_path, c="copy", movflags="faststart", **{"metadata:g": meta_args}
            )
            .overwrite_output()
            .run(quiet=True)
        )
        return True
    except ffmpeg.Error as e:
        # 清理写出文件，如果有的话
        if os.path.exists(out_path):
            os.remove(out_path)
        raise RuntimeError("编辑元数据时出错") from e
