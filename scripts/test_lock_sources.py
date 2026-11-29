import importlib.util
from pathlib import Path
import subprocess
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]
SCRIPT = ROOT / 'scripts/lock-sources.py'
spec = importlib.util.spec_from_file_location('lock_sources', SCRIPT)
guard = importlib.util.module_from_spec(spec)
spec.loader.exec_module(guard)

CRATES_IO = guard.CRATES_IO
ZED_REV = 'a' * 40
OTHER_REV = 'b' * 40


def package(name, version, dependencies=(), source=CRATES_IO, checksum=None):
    entry = {'name': name, 'version': version}
    if source:
        entry['source'] = source
        if source == CRATES_IO:
            entry['checksum'] = checksum or f'sum-{name}-{version}'
    if dependencies:
        entry['dependencies'] = list(dependencies)
    return entry


def git(url, rev, commit=None):
    return f'git+{url}?rev={rev}#{commit or rev}'


def gpui_lock(**replaced):
    packages = {
        'media_tagger_gpui': package('media_tagger_gpui', '0.1.1', ['gpui', 'media_tagger_core'], source=None),
        'media_tagger_core': package('media_tagger_core', '0.1.1', ['rusqlite', 'rand 0.8.5'], source=None),
        'rusqlite': package('rusqlite', '0.41.1', ['libsqlite3-sys']),
        'libsqlite3-sys': package('libsqlite3-sys', '0.39.1'),
        'rand 0.8': package('rand', '0.8.5'),
        'rand 0.9': package('rand', '0.9.4'),
        'gpui': package('gpui', '0.2.2', ['rand 0.9.4'], source=git(guard.ZED, ZED_REV)),
    }
    packages.update(replaced)
    return [entry for entry in packages.values() if entry is not None]


def lock_text(packages):
    lines = ['version = 4', '']
    for entry in packages:
        lines.append('[[package]]')
        for field in ('name', 'version', 'source', 'checksum'):
            if field in entry:
                lines.append(f'{field} = "{entry[field]}"')
        if 'dependencies' in entry:
            lines.append('dependencies = [')
            lines.extend(f' "{reference}",' for reference in entry['dependencies'])
            lines.append(']')
        lines.append('')
    return '\n'.join(lines)


def manifest_text(rev=ZED_REV, extra=''):
    return f'''[workspace]
members = ["crates/media_tagger_gpui"]

[workspace.dependencies]
media_tagger_core = {{ path = "crates/media_tagger_core" }}
serde_json = "1.0"
gpui = {{ git = "{guard.ZED}", rev = "{rev}" }}
gpui_platform = {{ git = "{guard.ZED}", rev = "{rev}" }}
{extra}'''


class SourceTests(unittest.TestCase):
    def test_crates_io_zed_and_repositories_pinned_by_zed_pass(self):
        packages = gpui_lock()
        for url, rev in guard.PINNED_BY_ZED.items():
            packages.append(package(f'pinned-{len(packages)}', '1.0.0', source=git(url, rev)))
        self.assertEqual(guard.source_problems(packages, ZED_REV), [])

    def test_another_zed_commit_fails(self):
        packages = gpui_lock(gpui=package('gpui', '0.2.2', ['rand 0.9.4'], source=git(guard.ZED, OTHER_REV)))
        problems = guard.source_problems(packages, ZED_REV)
        self.assertEqual(len(problems), 1)
        self.assertIn(f'expected {ZED_REV}', problems[0])

    def test_an_unreviewed_git_repository_or_registry_fails(self):
        for source, expected in (
                (git('https://github.com/someone/gpui-fork', OTHER_REV), 'neither Zed nor pinned by Zed'),
                (git(next(iter(guard.PINNED_BY_ZED)), OTHER_REV), 'expected '),
                ('git+https://github.com/zed-industries/zed?branch=main#' + ZED_REV, 'unsupported source'),
                ('registry+https://example.invalid/index', 'unsupported source')):
            with self.subTest(source=source):
                problems = guard.source_problems(gpui_lock(extra=package('extra', '1.0.0', source=source)), ZED_REV)
                self.assertEqual(len(problems), 1)
                self.assertIn(expected, problems[0])

    def test_third_party_gpui_packages_are_refused_even_from_crates_io(self):
        for name in ('gpui-component', 'gpui-pre'):
            with self.subTest(name=name):
                problems = guard.source_problems(gpui_lock(extra=package(name, '0.5.0')), ZED_REV)
                self.assertEqual(len(problems), 1)
                self.assertIn('refused', problems[0])

    def test_manifest_pins_one_full_zed_rev(self):
        with tempfile.TemporaryDirectory(prefix='tagrove-gpui-lock-test-') as temporary:
            manifest = Path(temporary) / 'Cargo.toml'
            manifest.write_text(manifest_text())
            self.assertEqual(guard.pinned_zed_rev(manifest), ZED_REV)
            for text, expected in (
                    (manifest_text(extra=f'sum_tree = {{ git = "{guard.ZED}", rev = "{OTHER_REV}" }}\n'),
                     'expected one pinned Zed rev'),
                    (manifest_text(rev='d01b134'), 'full 40-character rev'),
                    (manifest_text(extra=f'sum_tree = {{ git = "{guard.ZED}", branch = "main" }}\n'),
                     'full 40-character rev'),
                    (manifest_text(extra='other = { git = "https://github.com/someone/other", rev = "'
                                         + OTHER_REV + '" }\n'), 'only ' + guard.ZED),
                    ('[workspace]\nmembers = []\n', 'expected one pinned Zed rev')):
                with self.subTest(expected=expected, text=text[-80:]):
                    manifest.write_text(text)
                    with self.assertRaisesRegex(ValueError, expected):
                        guard.pinned_zed_rev(manifest)


class ReviewedSources(unittest.TestCase):
    def test_the_reviewed_git_sources_are_zed_at_its_rev_and_what_it_pins(self):
        with tempfile.TemporaryDirectory(prefix='tagrove-lock-sources-test-') as temporary:
            root = Path(temporary)
            (root / 'src-gpui').mkdir()
            (root / 'src-gpui/Cargo.toml').write_text(manifest_text())
            self.assertEqual(guard.reviewed_git_sources(root), {guard.ZED: ZED_REV, **guard.PINNED_BY_ZED})


class CommandTests(unittest.TestCase):
    def repository(self, gpui, manifest=None):
        temporary = tempfile.TemporaryDirectory(prefix='tagrove-lock-sources-test-')
        self.addCleanup(temporary.cleanup)
        root = Path(temporary.name)
        (root / 'src-gpui').mkdir()
        (root / 'src-gpui/Cargo.lock').write_text(lock_text(gpui))
        (root / 'src-gpui/Cargo.toml').write_text(manifest or manifest_text())
        return root

    def run_guard(self, root):
        return subprocess.run(['python3', str(SCRIPT), '--repo', str(root)], capture_output=True, text=True)

    def test_command_passes_on_reviewed_sources(self):
        result = self.run_guard(self.repository(gpui_lock()))
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn(f'7 packages from reviewed sources; Zed pinned at {ZED_REV}', result.stdout)

    def test_command_fails_on_an_unreviewed_source_and_on_a_missing_lock(self):
        foreign = gpui_lock(extra=package('extra', '1.0.0', source=git('https://github.com/someone/extra', OTHER_REV)))
        result = self.run_guard(self.repository(foreign))
        self.assertEqual(result.returncode, 1)
        self.assertIn('neither Zed nor pinned by Zed', result.stderr)
        root = self.repository(gpui_lock())
        (root / 'src-gpui/Cargo.lock').unlink()
        result = self.run_guard(root)
        self.assertEqual(result.returncode, 1)
        self.assertIn('Lock source check failed', result.stderr)

    def test_the_repository_lock_passes(self):
        result = self.run_guard(ROOT)
        self.assertEqual(result.returncode, 0, result.stderr)


if __name__ == '__main__':
    unittest.main()
