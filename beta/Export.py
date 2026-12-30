"""Create the source ZIP from reviewed tracked files plus locked dependency sources."""
from pathlib import Path
import zipfile, subprocess, sys, json, hashlib, re, os, tomllib

def git(*args):
    return subprocess.check_output(['git',*args]).decode().strip()
def export(dest,vendor,cargo_config):
    if git('status','--porcelain'):raise SystemExit("A clean release worktree is required")
    sha=git("rev-parse","HEAD")
    if dest.exists():raise SystemExit("Refusing to replace a source archive")
    # Take the original blob contents, even on worktrees with CRLF conversion.
    subprocess.run(['git','archive','--format=zip','--prefix=Viewer/','-o',str(dest),sha],check=True)
    with zipfile.ZipFile(dest,'a',zipfile.ZIP_DEFLATED,compresslevel=2) as z:
        z.writestr("Viewer/LANTERN-REVISION",sha+"\n")
        config=re.sub('directory = .*','directory = "vendor"',cargo_config.read_text(encoding='utf-8-sig'))
        if '.cargo' in config or ':\\' in config:raise ValueError("Non-portable Cargo configuration")
        z.writestr("Viewer/.cargo/config.toml",config.replace('\r\n','\n'))
        required = {p["name"]+"-"+p["version"]:p.get("checksum")
                    for p in tomllib.loads(Path("Cargo.lock").read_text())["package"] if "source" in p}
        for name, expected in sorted(required.items()):
            folder=vendor/name
            if not folder.is_dir() or folder.is_symlink(): raise ValueError(name)
            # Cargo's vendor manifest is the positive allowlist for each dependency.
            checksum=folder/'.cargo-checksum.json'
            manifest=json.loads(checksum.read_bytes())
            if manifest['package'] != expected: raise ValueError(name)
            files=manifest['files']
            for key,value in list(files.items())+[('.cargo-checksum.json',None)]:
                path=folder/key
                if path.is_symlink() or not path.resolve().is_relative_to(folder.resolve()):raise ValueError(key)
                data=path.read_bytes()
                if value and hashlib.sha256(data).hexdigest()!=value:raise ValueError(key)
                z.writestr('Viewer/vendor/'+folder.name+'/'+key,data)
    with zipfile.ZipFile(dest) as z:
        if len(z.namelist())!=len(set(z.namelist())) or z.testzip():raise ValueError("Archive check failed")
        for s in z.namelist():
            if not s.startswith('Viewer/') or '..' in Path(s).parts or '\\' in s or ':' in s or '/.git/' in s:raise ValueError(s)
        print(sha,len(z.infolist()),dest.stat().st_size)
if __name__=='__main__':export(*(Path(arg) for arg in sys.argv[1:]))
