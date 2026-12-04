import importlib.util
import json
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]
SCRIPT = ROOT / 'scripts/gpui-font-instances.py'
spec = importlib.util.spec_from_file_location('gpui_font_instances', SCRIPT)
fonts = importlib.util.module_from_spec(spec)
# dataclasses looks the module up while the class is built.
sys.modules[spec.name] = fonts
spec.loader.exec_module(fonts)

HAS_FONTTOOLS = fonts.fonttools_version() is not None
OUTPUT = ROOT / fonts.OUTPUT_DIR


def copy_of_the_fonts(target):
    """The sources and the committed instances (one directory) in the layout of the repository."""
    shutil.copytree(OUTPUT, target / fonts.OUTPUT_DIR)
    return target / fonts.OUTPUT_DIR


class CommittedInstances(unittest.TestCase):
    """The files in the repository are what the script makes of the bundled fonts."""

    def test_the_committed_instances_pass_the_check(self):
        result = subprocess.run([sys.executable, str(SCRIPT), '--check'], capture_output=True, text=True)
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertIn(f'check passed: {len(fonts.INSTANCES)} instances', result.stdout)
        # With the recorded fontTools every instance was built again and compared;
        # otherwise the check says what it left out.
        recorded = json.loads((OUTPUT / fonts.MANIFEST).read_text())['fonttools']
        built_again = fonts.fonttools_version() == recorded
        self.assertEqual('note: ' not in result.stdout, built_again, result.stdout)

    def test_the_command_line_check_fails_with_the_problems_and_the_remedy(self):
        with tempfile.TemporaryDirectory() as tmp:
            out = copy_of_the_fonts(Path(tmp))
            (out / fonts.MANIFEST).write_text('{}')
            result = subprocess.run([sys.executable, str(SCRIPT), '--check', '--repo', tmp],
                                    capture_output=True, text=True)
        self.assertEqual(result.returncode, 1)
        self.assertIn('GPUI font instances check failed:', result.stderr)
        self.assertIn('instances.json names other sources than the script reads', result.stderr)
        self.assertIn(f'python3 {fonts.GENERATOR}', result.stderr)

    def test_the_sources_lie_next_to_the_instances(self):
        self.assertEqual(fonts.SOURCE_DIR, fonts.OUTPUT_DIR)
        made = {instance.file for instance in fonts.INSTANCES}
        self.assertEqual(sorted(path.name for path in OUTPUT.glob('*.ttf') if path.name not in made),
                         fonts.source_names())

    def test_the_sources_declare_no_reserved_font_name(self):
        # OFL condition 3: a modified version must not carry a Reserved Font Name. The
        # instances keep the family names, which is allowed because none is reserved.
        for license_file in fonts.LICENSES.values():
            text = (OUTPUT / license_file).read_text()
            self.assertIn('SIL OPEN FONT LICENSE Version 1.1', text)
            header = text.split('This Font Software is licensed', 1)[0]
            self.assertTrue(header.startswith('Copyright'), license_file)
            self.assertNotIn('Reserved Font Name', header, license_file)

    def test_every_face_has_a_file_and_names_of_its_own(self):
        self.assertEqual(len({instance.file for instance in fonts.INSTANCES}), len(fonts.INSTANCES))
        self.assertEqual(len({instance.postscript_name for instance in fonts.INSTANCES}), len(fonts.INSTANCES))
        self.assertEqual(len({instance.full_name for instance in fonts.INSTANCES}), len(fonts.INSTANCES))
        # 400 is the variable file itself.
        self.assertNotIn(400, [instance.weight for instance in fonts.INSTANCES])
        self.assertEqual([instance.file for instance in fonts.INSTANCES],
                         ['PlusJakartaSans-500.ttf', 'PlusJakartaSans-600.ttf', 'PlusJakartaSans-700.ttf',
                          'Sora-600.ttf', 'JetBrainsMono-500.ttf', 'JetBrainsMono-600.ttf'])

    def test_every_source_has_a_licence(self):
        self.assertEqual(sorted(fonts.LICENSES), fonts.source_names())


@unittest.skipUnless(HAS_FONTTOOLS, 'fontTools is not installed')
class InstanceContents(unittest.TestCase):
    """What a font file says about itself, read back with fontTools."""

    @classmethod
    def setUpClass(cls):
        from fontTools.ttLib import TTFont
        cls.TTFont = TTFont

    def test_every_source_is_variable_with_its_default_at_400(self):
        # The variable file is the face of weight 400 (ADR 0047): its default instance
        # must be that weight, or regular text would be drawn at another one.
        for name in fonts.source_names():
            with self.subTest(name):
                font = self.TTFont(ROOT / fonts.SOURCE_DIR / name)
                axes = {axis.axisTag: axis for axis in font['fvar'].axes}
                self.assertEqual(axes['wght'].defaultValue, 400.0)
                self.assertEqual(font['OS/2'].usWeightClass, 400)

    def test_every_axis_but_the_weight_stays_at_its_default(self):
        for name in fonts.source_names():
            font = self.TTFont(ROOT / fonts.SOURCE_DIR / name)
            axes = {axis.axisTag: axis.defaultValue for axis in font['fvar'].axes}
            self.assertEqual(fonts.location(font, 600), axes | {'wght': 600.0}, name)
        mono = self.TTFont(ROOT / fonts.SOURCE_DIR / 'JetBrainsMono.ttf')
        self.assertEqual(fonts.location(mono, 600), {'wght': 600.0})
        with self.assertRaisesRegex(ValueError, 'outside the wght axis'):
            fonts.location(mono, 900)

    def test_each_instance_is_static_and_named_for_its_weight(self):
        postscript_names = set()
        for instance in fonts.INSTANCES:
            with self.subTest(instance.file):
                font = self.TTFont(OUTPUT / instance.file)
                source = self.TTFont(ROOT / fonts.SOURCE_DIR / instance.source)
                for table in ('fvar', 'gvar', 'avar', 'HVAR', 'MVAR'):
                    self.assertNotIn(table, font)
                name = font['name']
                self.assertEqual(font['OS/2'].usWeightClass, instance.weight)
                # The family font matching files the face under: the typographic
                # family where there is one, else the family.
                self.assertEqual(name.getDebugName(16) or name.getDebugName(1), instance.family)
                self.assertEqual(name.getDebugName(17) or name.getDebugName(2), instance.style)
                self.assertEqual(name.getDebugName(4), instance.full_name)
                self.assertEqual(name.getDebugName(6), instance.postscript_name)
                self.assertTrue(name.getDebugName(3).endswith(f';{instance.postscript_name}'))
                self.assertIsNone(name.getDebugName(25))
                bold = instance.weight == fonts.BOLD
                self.assertEqual(name.getDebugName(2), 'Bold' if bold else 'Regular')
                self.assertEqual(bool(font['OS/2'].fsSelection & fonts.FS_SELECTION_BOLD), bold)
                self.assertEqual(bool(font['OS/2'].fsSelection & fonts.FS_SELECTION_REGULAR), not bold)
                self.assertEqual(bool(font['head'].macStyle & fonts.MAC_STYLE_BOLD), bold)
                # The same glyphs and the same copyright as the source.
                self.assertEqual(font.getGlyphOrder(), source.getGlyphOrder())
                self.assertEqual(name.getDebugName(0), source['name'].getDebugName(0))
                self.assertEqual(name.getDebugName(13), source['name'].getDebugName(13))
                self.assertEqual(font['head'].modified, source['head'].modified)
                postscript_names.add(name.getDebugName(6))
        self.assertEqual(len(postscript_names), len(fonts.INSTANCES))

    def test_a_heavier_instance_is_wider(self):
        advances = {}
        for instance in fonts.INSTANCES:
            if instance.family != 'JetBrains Mono':
                font = self.TTFont(OUTPUT / instance.file)
                advances.setdefault(instance.family, []).append(
                    font['hmtx'].metrics[font.getBestCmap()[ord('m')]][0])
        # tests/process/fonts.rs of the adapter measures the same advances through GPUI.
        self.assertEqual(advances, {'Plus Jakarta Sans': [913, 919, 924], 'Sora': [978]})

    def test_building_twice_gives_the_same_bytes(self):
        instance = fonts.INSTANCES[0]
        source = ROOT / fonts.SOURCE_DIR / instance.source
        self.assertEqual(fonts.build(source, instance), fonts.build(source, instance))


class Check(unittest.TestCase):
    """What the check reports for a broken copy. It is given no fontTools here, so the
    checksums alone have to catch each case."""

    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.repo = Path(self.tmp.name)
        self.out = copy_of_the_fonts(self.repo)
        installed = fonts.fonttools_version
        fonts.fonttools_version = lambda: None
        self.addCleanup(setattr, fonts, 'fonttools_version', installed)

    def problems(self):
        problems, notes = fonts.check(self.repo)
        self.assertEqual(notes, ['fontTools is not installed: the instances were not built again'])
        return problems

    def test_an_untouched_copy_passes_without_fonttools(self):
        self.assertEqual(self.problems(), [])

    def test_a_changed_instance_fails(self):
        path = self.out / 'PlusJakartaSans-600.ttf'
        data = bytearray(path.read_bytes())
        data[-1] ^= 1
        path.write_bytes(data)
        self.assertEqual(self.problems(),
                         [f'{fonts.OUTPUT_DIR}/PlusJakartaSans-600.ttf differs from its checksum in instances.json'])

    def test_a_replaced_source_fails(self):
        path = self.repo / fonts.SOURCE_DIR / 'Sora.ttf'
        path.write_bytes(path.read_bytes() + b'\0')
        self.assertEqual(self.problems(),
                         [f'{fonts.SOURCE_DIR}/Sora.ttf is not the file the instances were cut from'])

    def test_a_missing_instance_fails(self):
        (self.out / 'JetBrainsMono-600.ttf').unlink()
        problems = self.problems()
        self.assertEqual(len(problems), 1)
        self.assertIn('JetBrainsMono-600.ttf', problems[0])

    def test_a_font_file_the_script_does_not_make_fails(self):
        shutil.copy(self.out / 'PlusJakartaSans-500.ttf', self.out / 'PlusJakartaSans-800.ttf')
        self.assertEqual(self.problems(),
                         [f'{fonts.OUTPUT_DIR} holds font files the script does not make: PlusJakartaSans-800.ttf'])

    def test_a_record_that_describes_another_face_fails(self):
        path = self.out / fonts.MANIFEST
        manifest = json.loads(path.read_text())
        manifest['instances'][1]['weight'] = 610
        manifest['instances'].append(dict(manifest['instances'][0], file='PlusJakartaSans-900.ttf'))
        path.write_text(json.dumps(manifest))
        self.assertEqual(self.problems(), [
            'instances.json does not describe PlusJakartaSans-600.ttf as the script does',
            'instances.json lists instances the script does not make: PlusJakartaSans-900.ttf',
        ])

    def test_a_missing_record_fails(self):
        (self.out / fonts.MANIFEST).unlink()
        problems, notes = fonts.check(self.repo)
        self.assertEqual(len(problems), 1)
        self.assertIn('instances.json', problems[0])
        self.assertEqual(notes, [])

    def test_a_changed_licence_fails(self):
        (self.out / 'Sora-OFL.txt').write_text('all rights reserved\n')
        self.assertEqual(self.problems(),
                         [f'{fonts.OUTPUT_DIR}/Sora-OFL.txt is not the OFL 1.1 notice of its font'])

    def test_another_fonttools_version_is_a_note_not_a_failure(self):
        fonts.fonttools_version = lambda: '0.0.1'
        problems, notes = fonts.check(self.repo)
        self.assertEqual(problems, [])
        self.assertEqual(len(notes), 1)
        self.assertIn('fontTools 0.0.1 is installed', notes[0])

    def test_writing_needs_fonttools(self):
        with self.assertRaises(fonts.FontToolsMissing):
            fonts.write(self.repo)


@unittest.skipUnless(HAS_FONTTOOLS, 'fontTools is not installed')
class Rebuild(unittest.TestCase):
    def test_an_instance_with_a_matching_checksum_but_other_bytes_fails(self):
        # Someone replaced an instance and updated its checksum by hand: only building
        # it again can tell.
        with tempfile.TemporaryDirectory() as tmp:
            repo = Path(tmp)
            out = copy_of_the_fonts(repo)
            manifest = json.loads((out / fonts.MANIFEST).read_text())
            if manifest['fonttools'] != fonts.fonttools_version():
                self.skipTest('the instances were built with another fontTools version')
            other = (out / 'PlusJakartaSans-500.ttf').read_bytes()
            (out / 'PlusJakartaSans-600.ttf').write_bytes(other)
            manifest['instances'][1] |= {'bytes': len(other), 'sha256': fonts.sha256(other)}
            (out / fonts.MANIFEST).write_text(json.dumps(manifest))
            problems, _ = fonts.check(repo)
            self.assertEqual(problems, [f'{fonts.OUTPUT_DIR}/PlusJakartaSans-600.ttf is not what the script builds'])

    def test_writing_reproduces_the_committed_files(self):
        with tempfile.TemporaryDirectory() as tmp:
            repo = Path(tmp)
            (repo / fonts.SOURCE_DIR).mkdir(parents=True)
            for name in [*fonts.source_names(), *fonts.LICENSES.values()]:
                shutil.copy(ROOT / fonts.SOURCE_DIR / name, repo / fonts.SOURCE_DIR / name)
            manifest = fonts.write(repo)
            committed = json.loads((OUTPUT / fonts.MANIFEST).read_text())
            if committed['fonttools'] != fonts.fonttools_version():
                self.skipTest('the instances were built with another fontTools version')
            self.assertEqual(manifest, committed)
            written = sorted(path.name for path in (repo / fonts.OUTPUT_DIR).iterdir())
            self.assertEqual(written, sorted([fonts.MANIFEST, *fonts.LICENSES.values(), *fonts.source_names(),
                                              *(instance.file for instance in fonts.INSTANCES)]))


if __name__ == '__main__':
    unittest.main()
