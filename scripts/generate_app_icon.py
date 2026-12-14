"""Regenerate Windows ICO resources, preview PNG and tray icon data URIs from assets/app-icon.svg."""
import base64
import io
from pathlib import Path
from PIL import Image
from resvg_py import svg_to_bytes

root = Path(__file__).resolve().parents[1]
master = (root / 'assets/app-icon.svg').read_text(encoding='utf-8')
variants = {
    'app': master,
    'offline': (master
                .replace('#1E7053', '#66776E').replace('#34A87E', '#95A69D')
                .replace('#278B67', '#809188').replace('#52D4A3', '#B2C1B9')),
    'connecting': (master
                   .replace('#1E7053', '#AF8224').replace('#34A87E', '#E2B652')
                   .replace('#278B67', '#CC9D36').replace('#52D4A3', '#F4D17A')),
}
for name, svg in variants.items():
    png = svg_to_bytes(svg_string=svg, width=256, height=256)
    if name == 'app':
        (root / 'assets/app-icon.png').write_bytes(png)
    image = Image.open(io.BytesIO(png)).convert('RGBA')
    image.save(root / 'assets' / f'{name}.ico', format='ICO',
               sizes=[(n, n) for n in (16, 20, 24, 32, 40, 48, 64, 128, 256)])
    tray_png = svg_to_bytes(svg_string=svg, width=32, height=32)
    uri = 'data:image/png;base64,' + base64.b64encode(tray_png).decode('ascii')
    (root / 'assets' / f'tray-{name}.uri').write_text(uri, encoding='ascii')
print('Generated pure-mark ICO resources, preview PNG and tray data URIs from assets/app-icon.svg.')
