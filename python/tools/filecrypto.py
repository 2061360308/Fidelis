import os
from cryptography.hazmat.primitives.ciphers import Cipher, algorithms
from cryptography.hazmat.backends import default_backend


def encryptFile(input_path, output_path, key: bytes, nonce: bytes) -> bool:
    """
    用 ChaCha20 加密文件，适合大文件，密钥32字节，nonce 16字节。
    """
    try:
        chunk_size = 1024 * 1024
        with open(input_path, 'rb') as fin, open(output_path, 'wb') as fout:
            offset = 0
            while True:
                chunk = fin.read(chunk_size)
                if not chunk:
                    break
                enc_chunk = encryptBytes(chunk, offset, key, nonce)
                fout.write(enc_chunk)
                offset += len(chunk)
    except Exception as e:
        raise RuntimeError('加密文件时出错') from e
    
    return True

def encryptBytes(data: bytes, start_offset: int, key: bytes, nonce: bytes) -> bytes:
    """
    按需加密任意位置的数据块，支持 start_offset。
    """
    algorithm = algorithms.ChaCha20(key, nonce)
    cipher = Cipher(algorithm, mode=None, backend=default_backend())
    encryptor = cipher.encryptor()
    if start_offset > 0:
        encryptor.update(b'\x00' * start_offset)
    return encryptor.update(data)

def decryptBytes(data: bytes, start_offset: int, key: bytes, nonce: bytes) -> bytes:
    """按需解密任意位置的数据块，支持 start_offset。"""
    algorithm = algorithms.ChaCha20(key, nonce)
    cipher = Cipher(algorithm, mode=None, backend=default_backend())
    decryptor = cipher.decryptor()
    if start_offset > 0:
        decryptor.update(b'\x00' * start_offset)
    return decryptor.update(data)