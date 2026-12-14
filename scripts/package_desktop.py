"""Package the compiled native app, corresponding source and demo validation evidence."""
import argparse
from datetime import datetime, timezone
import hashlib
import json
from pathlib import Path
import re
import shutil
import struct
import zipfile

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument('--preview', action='store_true',
                    help='Produce a clearly labelled preview release.')
args = parser.parse_args()
root = Path(__file__).resolve().parents[1]
version = re.search(r'project\(ScauNativeAuth VERSION ([\d.]+)',
                    (root / 'CMakeLists.txt').read_text(encoding='utf-8')).group(1)
variant = '-preview' if args.preview else ''
stage = root / 'out' / f'scau-link-{version}-win-x64{variant}'
proof = root / 'docs' / f'ui-native-{version}{variant}'
validation = root / 'docs' / f'validation-{version}.json'
assert stage.is_dir() and stage.resolve().parent == (root / 'out').resolve()
report = json.loads(validation.read_text(encoding='utf-8-sig'))
checks = json.loads((proof / 'interaction-checks.json').read_text(encoding='utf-8-sig'))
if args.preview:
    assert report['releaseChannel'] == 'preview'
    if report['nativeUiChecks']['status'] == 'blocked':
        assert report['nativeUiChecks']['reason']
        assert checks == [], 'Preview must not imply that blocked UI checks were performed'
    else:
        assert report['nativeUiChecks']['status'] == 'passed' and checks and all(c['passed'] for c in checks)
        assert report.get('previewReason'), 'A UI-verified preview must state its remaining release limitation'
else:
    assert report.get('releaseChannel', 'release') == 'release', 'Preview report cannot validate a release'
    assert checks and all(c['passed'] for c in checks), 'Unresolved native UI checks'
test_log = root / 'build/Testing/Temporary/LastTest.log'
tests = test_log.read_text(encoding='utf-8', errors='replace')
test_count = report['automatedTests']['total']
assert report['automatedTests']['passed'] == test_count
assert tests.count('Test Passed.') == test_count and 'Test Failed.' not in tests


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def collect_source_files():
    files = [root / name for name in ['CMakeLists.txt', 'README.md', 'LICENSE', 'THIRD_PARTY_NOTICES.md']
             if (root / name).is_file()]
    for folder in ['src', 'tests', 'scripts', 'installer', 'third_party', 'assets']:
        base = root / folder
        if not base.is_dir():
            continue
        files.extend(p for p in base.rglob('*') if p.is_file()
                     and '__pycache__' not in p.parts
                     and p.suffix.lower() not in {'.pyc', '.pdb', '.obj', '.exe', '.dll', '.lib', '.cur', '.ani', '.gz'})
    for doc in ['docs/desktop-package-README.txt', 'docs/installer-README.txt']:
        if (root / doc).is_file():
            files.append(root / doc)
    return sorted(set(files))


for name in ['SCAU-Link.exe', 'scau-auth.exe', 'scau-update.exe']:
    assert sha(stage / name) == sha(root / 'build/Release' / name), f'Stale executable: {name}'
binary = (stage / 'SCAU-Link.exe').read_bytes()
pe = struct.unpack_from('<I', binary, 0x3c)[0]
assert binary[:2] == b'MZ' and binary[pe:pe + 4] == b'PE\0\0'
assert struct.unpack_from('<H', binary, pe + 4)[0] == 0x8664
assert struct.unpack_from('<H', binary, pe + 24 + 68)[0] == 2

for name in ['LICENSE', 'THIRD_PARTY_NOTICES.md']:
    shutil.copy2(root / name, stage / name)
source_dir = stage / 'source'
if source_dir.exists():
    shutil.rmtree(source_dir)
for path in collect_source_files():
    target = source_dir / path.relative_to(root)
    target.parent.mkdir(parents=True, exist_ok=True)
    shutil.copy2(path, target)
    assert sha(path) == sha(target), f'Source snapshot mismatch: {path}'

readme = (root / 'docs/desktop-package-README.txt').read_text(encoding='utf-8-sig').replace('{VERSION}', version)
if args.preview:
    readme = '预览版：' + report.get('previewReason', '仅完成本机自动化验证') + '，详见 verification.json。\n\n' + readme
(stage / 'README.txt').write_text(readme, encoding='utf-8')
shutil.copytree(proof, stage / 'screenshots', dirs_exist_ok=True)
shutil.copy2(validation, stage / 'verification.json')
shutil.copy2(test_log, stage / 'test-results.txt')

files = sorted(p for p in stage.rglob('*') if p.is_file() and p.name != 'manifest.json')
assert not any(p.suffix.lower() in {'.pcap', '.pcapng', '.scau'} for p in files)
assert not any(p.suffix.lower() in {'.cur', '.ani'} for p in files), 'Unexpected custom cursor asset'
manifest = {p.relative_to(stage).as_posix(): {'bytes': p.stat().st_size, 'sha256': sha(p)} for p in files}
(stage / 'manifest.json').write_text(json.dumps(manifest, ensure_ascii=False, indent=2) + '\n', encoding='utf-8')

archive = stage.parent / (stage.name + '.zip')
with zipfile.ZipFile(archive, 'w', zipfile.ZIP_DEFLATED, compresslevel=9) as z:
    for path in sorted(stage.rglob('*')):
        if path.is_file():
            z.write(path, stage.name + '/' + path.relative_to(stage).as_posix())
with zipfile.ZipFile(archive) as z:
    assert z.testzip() is None
    for name, detail in manifest.items():
        assert hashlib.sha256(z.read(stage.name + '/' + name)).hexdigest() == detail['sha256'], name

release = dict(version=version, releaseChannel='preview' if args.preview else 'release',
               archive=str(archive), bytes=archive.stat().st_size,
               sha256=sha(archive), entry=str(stage / 'SCAU-Link.exe'), files=len(manifest) + 1,
               packagedAt=datetime.now(timezone.utc).isoformat(), ctestPassed=test_count,
               uiChecksPassed=len(checks), uiChecksStatus=report['nativeUiChecks'].get('status', 'passed'),
               archiveIntegrityVerified=True, sourceSnapshotVerified=True)
(root / 'out' / f'scau-link-{version}{variant}-release.json').write_text(
    json.dumps(release, ensure_ascii=False, indent=2) + '\n', encoding='utf-8')
print(json.dumps(release, ensure_ascii=False))
