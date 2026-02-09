from fastapi import FastAPI, Request, HTTPException
from fastapi.responses import JSONResponse, StreamingResponse, HTMLResponse
from fastapi.middleware.cors import CORSMiddleware
from cryptography.hazmat.primitives.ciphers import Cipher, algorithms, modes
from cryptography.hazmat.backends import default_backend
from media import Media
import os
import base64

app = FastAPI()

app.add_middleware(
    CORSMiddleware,
    allow_origins=["*"],
    allow_credentials=True,
    allow_methods=["*"],
    allow_headers=["*"],
)

# ChaCha20 密钥和 nonce（密钥32字节，nonce 16字节，实际推荐12字节，但 cryptography 需16字节）

KEY = 'WmeUP8rLc1Q0JRwnNUpqgQj+cQ/8m4jJUqLg+4GskFM='
NONCE = 'mr6z3Hh8l3Z7SQ3M+9OTtw=='

KEY = base64.b64decode(KEY)
NONCE = base64.b64decode(NONCE)

@app.get('/lists')
def list_videos():
    dat_dir = './dats2/'
    files = [f for f in os.listdir(dat_dir) if f.endswith('.dat')]
    print(files)
    result = []
    for f in files:
        try:
            media = Media(file_path=os.path.join(dat_dir, f), key=KEY, nonce=NONCE)
            meta = media.metadata
            result.append({
                "id": f.replace('.dat', ''),
                "title": meta.get("t"),
                "genres": meta.get("g").split(',') if meta.get("g") else [],
                "tags": meta.get("tg").split(',') if meta.get("tg") else [],
                "cover": base64.b64encode(meta.get("c")['d']).decode('utf-8') if meta.get("c") else None,
            })
        except Exception as e:
            print(f"Error processing file {f}: {e}")
            continue
    return result

@app.get('/video/{id}')
async def video(id: str, request: Request):
    media = Media(file_path=os.path.join('./dats2/', f"{id}.dat"), key=KEY, nonce=NONCE)
    media_size = media.size
    range_header = request.headers.get('range')
    if not range_header:
        # 没有 Range，返回整个文件（不推荐，浏览器一般会带 Range）
        start, end = 0, media_size - 1
        print("No Range header, returning full file")
    else:
        # 解析 Range: bytes=start-end
        try:
            range_value = range_header.strip().split('=')[1]
            start_str, end_str = range_value.split('-')
            start = int(start_str)
            end = int(end_str) if end_str else media_size - 1
        except Exception:
            raise HTTPException(status_code=400, detail='Invalid Range header')
    chunk_size = end - start + 1
    def iterfile():
        remain = chunk_size
        offset = start
        block = 1024 * 1024
        while remain > 0:
            read_size = min(block, remain)
            data = media.get_chunk(offset, read_size)
            if not data:
                break
            yield data
            offset += len(data)
            remain -= len(data)
    headers = {
        'Content-Range': f'bytes {start}-{end}/{media_size}',
        'Accept-Ranges': 'bytes',
        'Content-Length': str(chunk_size),
        'Content-Type': 'video/mp4',
    }
    return StreamingResponse(iterfile(), status_code=206, headers=headers)


@app.get('/')
def index():
    # 返回player.html内容
    with open('player.html', 'r', encoding='utf-8') as f:
        content = f.read()
    return HTMLResponse(content=content)