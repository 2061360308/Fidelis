import tempfile
import os

temp_dir = os.path.join(os.path.dirname(__file__), '..', 'temp')
os.makedirs(temp_dir, exist_ok=True)

def NamedTemporaryFile(**kwargs):
    return tempfile.NamedTemporaryFile(dir=temp_dir, **kwargs)