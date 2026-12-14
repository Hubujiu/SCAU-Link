"""Build the pinned OpenSSL source as minimal native MSVC static libraries.

Both the pinned OpenSSL source archive and the portable Perl build tool are
downloaded on demand into build/deps with SHA-256 verification. Nothing is
installed system-wide and no prebuilt third-party TLS DLLs are redistributed.
"""
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import tarfile
import urllib.request
import zipfile

ROOT = Path(__file__).resolve().parents[1]
DEPS = ROOT / 'build/deps'
META = json.loads((ROOT / 'third_party/openssl/provenance.json').read_text(encoding='utf-8'))
PERL_VERSION = '5.42.3.1'
PERL_ZIP = f'strawberry-perl-{PERL_VERSION}-64bit-portable.zip'
PERL_SHA = '6a081a811781c30aca51dbc036afd93092af91e3297901f02c17043795a10690'
PERL_URL = 'https://github.com/StrawberryPerl/Perl-Dist-Strawberry/releases/download/SP_54231_64bit/' + PERL_ZIP


def digest(path):
    with path.open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()


def download(url, path, expected):
    if not path.exists():
        print('Downloading build dependency: ' + path.name, flush=True)
        part = path.with_suffix(path.suffix + '.part')
        with urllib.request.urlopen(url, timeout=60) as incoming, part.open('wb') as outgoing:
            shutil.copyfileobj(incoming, outgoing, 1024 * 1024)
        if digest(part) != expected:
            part.unlink(missing_ok=True)
            raise RuntimeError('Dependency SHA-256 mismatch: ' + path.name)
        part.replace(path)
    if digest(path) != expected:
        raise RuntimeError('Dependency SHA-256 mismatch: ' + path.name)


def main():
    DEPS.mkdir(parents=True, exist_ok=True)
    prefix = DEPS / 'openssl-install'
    stamp = prefix / 'scau-build.json'
    # Keep only TLS 1.2 (ECDHE-RSA-AES-GCM/CBC, P-256/P-384, MD5/RSA school cert compat)
    # and Ed25519 signature verification; strip all unused ciphers, protocols and tools.
    options = [
        'VC-WIN64A', 'no-asm', 'no-shared', 'no-tests', 'no-apps', 'no-docs', 'no-makedepend',
        'no-module', 'no-engine', 'no-dso', 'no-comp', 'no-legacy', 'no-quic',
        'no-ml-dsa', 'no-ml-kem', 'no-slh-dsa',
        'no-tls1', 'no-tls1_1', 'no-tls1_3', 'no-ssl3', 'no-dtls', 'no-dtls1', 'no-dtls1_2',
        'no-aria', 'no-bf', 'no-blake2', 'no-camellia', 'no-cast', 'no-chacha', 'no-cmac',
        'no-cms', 'no-cmp', 'no-ct', 'no-des', 'no-dh', 'no-dsa', 'no-ec2m',
        'no-gost', 'no-http', 'no-idea', 'no-md4', 'no-mdc2', 'no-ocb', 'no-ocsp',
        'no-poly1305', 'no-rc2', 'no-rc4', 'no-rmd160', 'no-scrypt', 'no-seed', 'no-siphash',
        'no-siv', 'no-sm2', 'no-sm3', 'no-sm4', 'no-srp', 'no-srtp', 'no-ts', 'no-whirlpool',
        'no-ui-console', 'no-async', 'no-autoload-config', 'no-filenames', 'no-deprecated',
    ]
    identity = {'version': META['version'], 'sourceSha256': META['sha256'], 'configure': options}
    if stamp.exists() and json.loads(stamp.read_text(encoding='utf-8')) == identity:
        if (prefix / 'include/openssl/ssl.h').is_file() and any((prefix / 'lib').glob('*ssl*.lib')):
            print('OpenSSL ' + META['version'] + ' native libraries are up to date.', flush=True)
            return
    source_archive = DEPS / META['archive']
    download(META['url'], source_archive, META['sha256'])
    source = DEPS / ('openssl-' + META['version'])
    if source.exists():
        shutil.rmtree(source)
    if prefix.exists():
        shutil.rmtree(prefix)
    with tarfile.open(source_archive) as archive:
        archive.extractall(DEPS, filter='data')
    perl_root = DEPS / ('strawberry-perl-' + PERL_VERSION)
    perl = perl_root / 'perl/bin/perl.exe'
    if not perl.exists():
        perl_archive = DEPS / PERL_ZIP
        download(PERL_URL, perl_archive, PERL_SHA)
        with zipfile.ZipFile(perl_archive) as archive:
            for item in archive.infolist():
                if item.filename.startswith('perl/') or (item.filename.startswith('c/bin/') and item.filename.endswith('.dll')):
                    target = (perl_root / item.filename).resolve()
                    if not target.is_relative_to(perl_root.resolve()):
                        raise RuntimeError('Unsafe portable tool archive path')
                    archive.extract(item, perl_root)
    vswhere = Path(os.environ.get('ProgramFiles(x86)', r'C:\Program Files (x86)')) / 'Microsoft Visual Studio/Installer/vswhere.exe'
    install = subprocess.check_output([str(vswhere), '-latest', '-products', '*', '-requires',
                                       'Microsoft.VisualStudio.Component.VC.Tools.x86.x64', '-property', 'installationPath'],
                                      text=True).strip()
    vcvars = Path(install) / 'VC/Auxiliary/Build/vcvars64.bat'
    if not vcvars.is_file():
        raise RuntimeError('Visual Studio C++ build environment is unavailable')
    log = DEPS / 'openssl-build.log'
    command = DEPS / 'build-openssl.cmd'
    configure = ' '.join(options + ['--libdir=lib', '"--prefix=' + str(prefix) + '"'])
    command.write_text(
        '@echo off\n'
        f'call "{vcvars}" > nul\n'
        'if errorlevel 1 exit /b 1\n'
        f'set "PATH={perl.parent};{perl_root / "c/bin"};%PATH%"\n'
        f'cd /d "{source}"\n'
        f'"{perl}" Configure {configure} > "{log}" 2>&1\n'
        'if errorlevel 1 exit /b 1\n'
        f'nmake /nologo build_libs >> "{log}" 2>&1\n'
        'if errorlevel 1 exit /b 1\n'
        f'nmake /nologo install_dev >> "{log}" 2>&1\n'
        'exit /b %errorlevel%\n', encoding='utf-8')
    print('Building minimal native OpenSSL ' + META['version'] + '; log: ' + str(log), flush=True)
    result = subprocess.run([os.environ.get('COMSPEC', r'C:\Windows\System32\cmd.exe'), '/d', '/c', str(command)])
    if result.returncode:
        print('\n'.join(log.read_text(encoding='utf-8', errors='replace').splitlines()[-35:]))
        raise RuntimeError('Native OpenSSL build failed')
    stamp.write_text(json.dumps(identity, indent=2) + '\n', encoding='utf-8')
    print('Native OpenSSL build completed.', flush=True)


if __name__ == '__main__':
    main()
