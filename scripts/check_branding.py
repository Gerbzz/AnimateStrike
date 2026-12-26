"""Approved logo asset and native-binding contracts. Requires Pillow."""
from pathlib import Path
from hashlib import sha256
from io import BytesIO
import json
import struct
import unittest
from PIL import Image
ROOT = Path(__file__).resolve().parents[1]
APP = "AnimateStrike"
PACKAGE = "animatestrike"
APPROVED = "4aaf789b16cef5fd9a00ab62f1b7e66f9067e880a81d9905ddb8db742326b6db"
APPROVED_ICO = "19e08d6ad20276b352397c623fc87415248fcbd1844a30089669fdf57739385d"
APPROVED_WEBP = "a69486253d7ece738538743703c16a885960b68751b994a1af87925483132b08"
class BrandingContract(unittest.TestCase):
    def test_exact_approved_source_and_provenance(self):
        path = ROOT / f"assets/branding/{APP}.png"
        self.assertEqual(sha256(path.read_bytes()).hexdigest(), APPROVED)
        im = Image.open(BytesIO(path.read_bytes())).convert("RGBA")
        self.assertEqual(im.size, (512, 512))
        self.assertEqual(im.getpixel((0, 0))[3], 0)
        self.assertEqual(im.getpixel((511, 511))[3], 0)
        metadata = json.loads((path.parent / "provenance.json").read_text(encoding="utf-8"))
        self.assertEqual(metadata["sha256"], APPROVED)
        self.assertEqual(metadata["derivatives"]["ico"]["sha256"], APPROVED_ICO)
    def test_runtime_derivative_and_binding(self):
        source = Image.open(ROOT / f"assets/branding/{APP}.png").convert("RGBA")
        self.assertTrue((ROOT / f"assets/branding/{APP}-128.rgba").exists(), "runtime derivative missing")
        self.assertEqual((ROOT / f"assets/branding/{APP}-128.rgba").read_bytes(), source.resize((128, 128), Image.Resampling.LANCZOS).tobytes())
        brand_code = (ROOT / "src/brand.rs").read_text(encoding="utf-8")
        platform_code = (ROOT / "src/platform.rs").read_text(encoding="utf-8")
        self.assertIn(".with_icon(app_icon())", platform_code)
        self.assertIn(f'include_bytes!("../assets/branding/{APP}-128.rgba")', brand_code)
        self.assertIn("width: 128, height: 128", brand_code)
    def test_readme_uses_canonical_source(self):
        original = ROOT / f"docs/branding/{APP}.webp"
        self.assertIn(f'docs/branding/{APP}.webp', (ROOT / "README.md").read_text(encoding="utf-8"))
        self.assertEqual(sha256(original.read_bytes()).hexdigest(), APPROVED_WEBP)
        with Image.open(original) as approved, Image.open(ROOT / f"assets/branding/{APP}.png") as runtime:
            self.assertEqual(approved.convert("RGBA").tobytes(), runtime.convert("RGBA").tobytes())
    def test_windows_resource(self):
        build_script = ROOT / "build.rs"
        build_channel = ROOT / "src/build_channel.rs"
        self.assertTrue(build_script.exists(), "Windows resource binding missing")
        code = build_script.read_text(encoding="utf-8")
        channel_code = build_channel.read_text(encoding="utf-8")
        self.assertIn(f'assets/branding/{APP}.ico', channel_code)
        self.assertIn(f'cargo:rerun-if-changed=assets/branding/{APP}.ico', code)
        data = (ROOT / f"assets/branding/{APP}.ico").read_bytes()
        self.assertEqual(sha256(data).hexdigest(), APPROVED_ICO)
        sizes = (16, 24, 32, 48, 64, 128, 256)
        self.assertEqual(struct.unpack_from("<HHH", data), (0, 1, len(sizes)))
        for i, size in enumerate(sizes):
            w,h,_,_,planes,bpp,length,offset = struct.unpack_from("<BBBBHHII", data, 6+16*i)
            self.assertEqual((w or 256,h or 256,planes,bpp),(size,size,1,32))
            frame = Image.open(BytesIO(data[offset:offset+length])).convert("RGBA")
            self.assertEqual(frame.size, (size, size))
            self.assertEqual(frame.getpixel((0, 0))[3], 0)
            self.assertEqual(frame.getpixel((size - 1, size - 1))[3], 0)
if __name__ == "__main__":
    unittest.main()
