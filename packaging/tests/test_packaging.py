import copy
import hashlib
import importlib.util
import json
import os
import io
import re
from pathlib import Path
import shutil
import subprocess
import tempfile
import tarfile
import unittest

ROOT = Path(__file__).resolve().parents[2]
spec = importlib.util.spec_from_file_location('generate', ROOT / 'packaging/flatpak/generate.py')
generate = importlib.util.module_from_spec(spec)
spec.loader.exec_module(generate)
spec = importlib.util.spec_from_file_location('verify_release', ROOT / 'packaging/flatpak/verify-release.py')
verify_release = importlib.util.module_from_spec(spec)
spec.loader.exec_module(verify_release)


def workspace_members():
    return generate.tomllib.loads((ROOT / 'src-gpui/Cargo.toml').read_text())['workspace']['members']


class ReleaseArchiveTests(unittest.TestCase):
    def test_public_archive_matches_checkout_and_rejects_ambiguous_inputs(self):
        with tempfile.TemporaryDirectory() as temporary:
            archive_path = Path(temporary) / 'release.tar.gz'
            for fault in [None, 'changed', 'symlink', 'duplicate', 'extra-root', 'publisher', 'release-fields']:
                with self.subTest(fault=fault):
                    with tarfile.open(archive_path, 'w:gz') as archive:
                        for name in [*verify_release.REQUIRED_INPUTS, verify_release.PUBLISHER_INPUT]:
                            data = (ROOT / name).read_bytes()
                            if name == verify_release.PUBLISHER_INPUT:
                                publisher = json.loads(data)
                                if fault == 'publisher':
                                    publisher['developerName'] = 'Different publisher'
                                if fault == 'release-fields':
                                    publisher['releaseSha256'] = 'a' * 64
                                data = json.dumps(publisher).encode()
                            member = tarfile.TarInfo('release/' + name)
                            if name == 'src-gpui/Cargo.lock' and fault == 'changed':
                                data += b'changed'
                            if name == 'src-gpui/Cargo.lock' and fault == 'symlink':
                                member.type = tarfile.SYMTYPE
                                member.linkname = '../Cargo.lock'
                                archive.addfile(member)
                                continue
                            member.size = len(data)
                            archive.addfile(member, io.BytesIO(data))
                            if name == 'src-gpui/Cargo.lock' and fault == 'duplicate':
                                archive.addfile(member, io.BytesIO(data))
                        if fault == 'extra-root':
                            archive.addfile(tarfile.TarInfo('elsewhere/input'))
                    if fault and fault != 'release-fields':
                        with self.assertRaises(ValueError):
                            verify_release.verify_archive(ROOT, archive_path)
                    else:
                        verify_release.verify_archive(ROOT, archive_path)


class ManifestTests(unittest.TestCase):
    def setUp(self):
        self.publisher = json.loads((ROOT / 'packaging/flatpak/publisher.json').read_text())

    def test_sources_match_lockfile_integrity_and_offline_build(self):
        manifest = generate.generate(ROOT, self.publisher)
        sources = manifest['modules'][-1]['sources']
        archives = {source['url']: source for source in sources if source['type'] == 'archive'}
        self.assertGreater(len(archives), 500)
        cargo = generate.tomllib.loads((ROOT / 'src-gpui/Cargo.lock').read_text())
        git_commits = {}
        for package in cargo['package']:
            source = package.get('source', '')
            if source == generate.CRATES_IO:
                url = f"https://static.crates.io/crates/{package['name']}/{package['name']}-{package['version']}.crate"
                self.assertEqual(archives[url]['sha256'], package['checksum'])
            elif source.startswith('git+'):
                url, commit = source[4:].split('?rev=')[0], source.split('#')[1]
                git_commits[url] = commit
        git = {source['url']: source for source in sources if source['type'] == 'git'}
        self.assertEqual({url: source['commit'] for url, source in git.items()}, git_commits)
        self.assertIn('https://github.com/zed-industries/zed', git)
        for source in git.values():
            self.assertRegex(source['commit'], r'^[0-9a-f]{40}$')
            self.assertNotIn('branch', source)
            self.assertNotIn('tag', source)
        config = next(source for source in sources if source.get('dest-filename') == 'config.toml')
        self.assertEqual(config['dest'], 'src-gpui/.cargo')
        replaced = generate.tomllib.loads(config['contents'])['source']
        self.assertEqual(replaced['crates-io']['replace-with'], 'vendored-sources')
        for url, commit in git_commits.items():
            self.assertEqual(replaced[f'git+{url}?rev={commit}'],
                             {'git': url, 'rev': commit, 'replace-with': 'vendored-sources'})
        self.assertNotIn('--share=network', manifest['finish-args'])
        # The GPUI binary needs no GTK or WebKitGTK, so no GNOME runtime (ADR 0062).
        self.assertEqual((manifest['runtime'], manifest['sdk'], manifest['runtime-version']),
                         ('org.freedesktop.Platform', 'org.freedesktop.Sdk', '25.08'))
        self.assertIn('--unshare=network', manifest['build-options']['build-args'])
        self.assertEqual(manifest['build-options']['env']['CARGO_NET_OFFLINE'], 'true')

    def test_cargo_runs_where_it_reads_the_generated_source_replacement(self):
        # Cargo reads .cargo/config.toml from its working directory and the ones above it,
        # never from beside --manifest-path: the build must run inside the directory that
        # holds the generated config, or the offline build resolves nothing.
        manifest = generate.generate(ROOT, self.publisher)
        config = next(source for source in manifest['modules'][-1]['sources']
                      if source.get('dest-filename') == 'config.toml')
        self.assertEqual(Path(config['dest']).name, '.cargo')
        install = (ROOT / 'packaging/flatpak/install.sh').read_text()
        builds = [line for line in install.splitlines() if re.search(r'\bcargo build\b', line)]
        self.assertEqual(len(builds), 1, builds)
        match = re.match(r'\s*\(cd (\S+) && .*\bcargo build\b(?!.*--manifest-path)', builds[0])
        self.assertIsNotNone(match, builds[0])
        self.assertEqual(Path(match.group(1)), Path(config['dest']).parent)
        vendor = generate.tomllib.loads(config['contents'])['source']['vendored-sources']['directory']
        self.assertEqual(Path(config['dest']).parent / vendor, Path('src-gpui/../cargo-vendor'))

    def test_the_build_installs_rust_only(self):
        manifest = generate.generate(ROOT, self.publisher)
        tools = manifest['modules'][0]
        self.assertEqual([source['dest'] for source in tools['sources']], ['toolchain-rust'])
        text = json.dumps(manifest)
        for word in ('bun', 'node', 'npm', 'BUN_'):
            self.assertNotIn(f'toolchain-{word}', text)
        self.assertFalse(any('registry.npmjs.org' in source.get('url', '')
                             for source in manifest['modules'][-1]['sources']))
        install = (ROOT / 'packaging/flatpak/install.sh').read_text()
        self.assertNotIn('bun ', install)
        self.assertIn('vendor_git.py', install)
        self.assertIn('MEDIATAGGER_GPUI_IDENTIFIER="$app_id"', install)
        self.assertEqual(set(json.loads((ROOT / 'packaging/linux/toolchains.json').read_text())), {'rust'})

    def test_an_unreviewed_git_source_is_refused(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            (root / 'scripts').mkdir()
            shutil.copy(ROOT / 'scripts/lock-sources.py', root / 'scripts/lock-sources.py')
            (root / 'src-gpui').mkdir()
            shutil.copy(ROOT / 'src-gpui/Cargo.toml', root / 'src-gpui/Cargo.toml')
            zed = generate.reviewed_git_sources(ROOT)['https://github.com/zed-industries/zed']
            for source, message in (
                    (f'git+https://github.com/someone/fork?rev={"b" * 40}#{"b" * 40}', 'Unreviewed Git source'),
                    (f'git+https://github.com/zed-industries/zed?rev={"c" * 40}#{"c" * 40}', 'Unreviewed Git source'),
                    (f'git+https://github.com/zed-industries/zed?branch=main#{zed}', 'full rev'),
                    ('registry+https://example.invalid/index', 'Unsupported Cargo source')):
                with self.subTest(source=source):
                    (root / 'src-gpui/Cargo.lock').write_text(
                        f'version = 4\n\n[[package]]\nname = "x"\nversion = "1.0.0"\nsource = "{source}"\n')
                    with self.assertRaisesRegex(ValueError, message):
                        generate.dependency_sources(root)
            (root / 'src-gpui/Cargo.lock').write_text(
                f'version = 4\n\n[[package]]\nname = "gpui"\nversion = "0.2.2"\n'
                f'source = "git+https://github.com/zed-industries/zed?rev={zed}#{zed}"\n')
            git = [source for source in generate.dependency_sources(root) if source['type'] == 'git']
            self.assertEqual(git, [{'type': 'git', 'url': 'https://github.com/zed-industries/zed', 'commit': zed,
                                    'dest': 'cargo-git/github.com-zed-industries-zed'}])

    def test_publication_rejects_local_and_profile_identities(self):
        with self.assertRaisesRegex(ValueError, 'placeholder'):
            generate.generate(ROOT, dict(self.publisher, appId='com.example.mediatagger'), True)
        for app_id in ['com.example.mediatagger.e2e', 'com.example.mediatagger.dev', 'bad/id',
                       'Org.tagrove.Tagrove', 'org.tagróve.Tagrove', 'org.a.b.c.d.Tagrove',
                       'org.tagrove.1App', 'org.' + 'a' * 250 + '.Tagrove']:
            with self.subTest(app_id=app_id), self.assertRaises(ValueError):
                generate.validate_publisher(dict(self.publisher, appId=app_id))
        generate.validate_publisher(dict(self.publisher, appId='org.tagrove.Tagrove-player'))

    def test_publisher_identity_local_profile_and_missing_release(self):
        publisher = self.publisher
        repository = generate.urlparse(publisher['repository'])
        owner, product = repository.path.strip('/').split('/')
        self.assertEqual(publisher['appId'], f'io.github.{owner.lower()}.{product.lower()}')
        self.assertEqual(publisher['developerId'], publisher['appId'])
        self.assertEqual(publisher['developerName'], 'Tagrove')
        with self.assertRaises(ValueError) as error:
            generate.generate(ROOT, publisher, True)
        for missing in ('releaseUrl', 'releaseRef', 'releaseDate', 'releaseSha256', 'screenshots'):
            self.assertIn(missing, str(error.exception))
        complete = dict(publisher, releaseUrl=publisher['repository'] + '/archive/refs/tags/v0.1.1.tar.gz',
                        releaseRef='v0.1.1', releaseDate='2026-09-13', releaseSha256='a'*64,
                        screenshots=[publisher['repository'] + '/raw/v0.1.1/gallery.png'])
        identity = (ROOT / 'src-gpui/crates/media_tagger_gpui/src/identity.rs').read_text()
        local_id = re.search(r'pub const RELEASE_IDENTIFIER: &str = "([^"]+)";', identity)[1]
        self.assertEqual(local_id, generate.LOCAL_APP_ID)
        for publication, expected_id in ((False, local_id), (True, publisher['appId'])):
            manifest = generate.generate(ROOT, complete, publication)
            self.assertEqual(manifest['app-id'], expected_id)
            sources = {s['dest-filename']: s['contents'] for s in manifest['modules'][-1]['sources']
                       if s['type'] == 'inline'}
            self.assertEqual(json.loads(sources['publisher.json'])['appId'], expected_id)
            self.assertIn('Icon=' + expected_id, sources['tagrove.desktop'])
            self.assertIn('StartupWMClass=' + expected_id + '\n', sources['tagrove.desktop'])
            self.assertIn('Exec=media_tagger\n', sources['tagrove.desktop'])
            metadata = generate.ET.fromstring(sources['tagrove.metainfo.xml'])
            self.assertEqual(metadata.findtext('id'), expected_id)
            self.assertEqual(metadata.findtext('launchable'), expected_id + '.desktop')
            self.assertEqual(metadata.findtext('developer/name'), publisher['developerName'])
            self.assertEqual(metadata.find('developer').attrib['id'], publisher['developerId'])
            self.assertEqual(metadata.findtext('url'), publisher['repository'])
            self.assertEqual(metadata.find('releases/release').attrib['version'], generate.app_version(ROOT))
            self.assertNotIn('--share=network', manifest['finish-args'])
        generate.validate_publisher(dict(complete, repository=publisher['repository'].upper().replace('HTTPS', 'https')), True)
        with self.assertRaisesRegex(ValueError, 'requires repository'):
            generate.validate_publisher(dict(complete, repository='https://github.com/another/tagrove'), True)
        self.assertEqual(self.publisher['appId'], publisher['appId'])

    def test_the_about_links_come_from_the_shared_publisher_file(self):
        about = (ROOT / 'src-gpui/crates/media_tagger_client/src/settings/about.rs').read_text()
        self.assertIn('include_str!("../../../../../packaging/flatpak/publisher.json")', about)
        self.assertTrue(self.publisher['repository'].startswith('https://'))

    def test_publication_shares_modules_and_uses_checksummed_release(self):
        publisher = dict(self.publisher, appId='org.tagrove.Tagrove', repository='https://github.com/tagrove/tagrove',
                         releaseUrl='https://github.com/tagrove/tagrove/archive/v1.0.tar.gz', releaseSha256='a'*64,
                         releaseRef='v1.0', releaseDate='2026-09-06', developerId='tagrove', developerName='Tagrove contributors',
                         screenshots=['https://tagrove.org/gallery.png'])
        local = generate.generate(ROOT, publisher)
        publication = generate.generate(ROOT, publisher, True)
        self.assertEqual(local['modules'][:-1], publication['modules'][:-1])
        self.assertEqual(publication['modules'][-1]['sources'][0]['sha256'], 'a'*64)
        self.assertFalse(any(source['type'] == 'dir' for source in publication['modules'][-1]['sources']))
        generate.validate_publisher(dict(publisher, appId='io.github.tagrove.tagrove'), True)
        with self.assertRaisesRegex(ValueError, 'requires repository'):
            generate.validate_publisher(dict(publisher, appId='io.github.someone.Tagrove'), True)
        for url in ['file:///tmp/source.tar.gz', 'https://127.0.0.1/source.tar.gz', 'https://example.com/a', 'https://host.local/a']:
            with self.subTest(url=url), self.assertRaises(ValueError):
                generate.generate(ROOT, dict(publisher, releaseUrl=url), True)



spec = importlib.util.spec_from_file_location('vendor_git', ROOT / 'packaging/flatpak/vendor_git.py')
vendor_git = importlib.util.module_from_spec(spec)
spec.loader.exec_module(vendor_git)
spec = importlib.util.spec_from_file_location('notices', ROOT / 'packaging/linux/notices.py')
notices = importlib.util.module_from_spec(spec)
spec.loader.exec_module(notices)


class VendorGitTests(unittest.TestCase):
    """vendor_git.py on a synthetic Git workspace: the forms of workspace inheritance the
    pinned Zed commit uses (package fields, dependency tables, path dependencies, lints)."""

    def workspace(self, root):
        checkout = root / 'cargo-git' / 'github.com-example-tool'
        (checkout / 'crates/widget/src').mkdir(parents=True)
        (checkout / 'crates/helper/src').mkdir(parents=True)
        (checkout / 'LICENSE-APACHE').write_text('Apache License\n')
        (checkout / 'Cargo.toml').write_text('''[workspace]
members = ["crates/widget", "crates/helper"]

[workspace.package]
version = "0.2.2"
edition = "2021"
license = "Apache-2.0"
publish = false

[workspace.dependencies]
helper = { path = "crates/helper" }
gfx = { git = "https://github.com/example/gfx", rev = "eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee" }
serde = { version = "1.0", features = ["derive"] }
anyhow = "1.0"

[workspace.lints.clippy]
all = "allow"
''')
        (checkout / 'crates/helper/Cargo.toml').write_text('''[package]
name = "helper"
version = "0.1.0"
edition.workspace = true
license.workspace = true
''')
        (checkout / 'crates/widget/Cargo.toml').write_text('''[package]
name = "widget"
version.workspace = true
edition.workspace = true
license.workspace = true
publish.workspace = true
readme.workspace = true

[lints]
workspace = true

[dependencies]
helper.workspace = true
serde = { workspace = true, features = ["rc"], optional = true }
anyhow.workspace = true
gfx = { workspace = true, features = ["wgsl"] }
local = { path = "../helper", package = "helper" }

[target.'cfg(target_os = "linux")'.dependencies]
anyhow = { workspace = true }

[dev-dependencies]
serde.workspace = true

[features]
default = []
rc = ["dep:serde"]
''')
        (checkout / 'crates/widget/src/lib.rs').write_text('')
        (checkout / 'crates/widget/LICENSE-APACHE').write_text('Apache License\n')
        rev = 'd' * 40
        lock = root / 'Cargo.lock'
        lock.write_text(f'''version = 4

[[package]]
name = "widget"
version = "0.2.2"
source = "git+https://github.com/example/tool?rev={rev}#{rev}"

[[package]]
name = "helper"
version = "0.1.0"
source = "git+https://github.com/example/tool?rev={rev}#{rev}"

[[package]]
name = "anyhow"
version = "1.0.0"
source = "registry+https://github.com/rust-lang/crates.io-index"

[[package]]
name = "gfx"
version = "30.0.0"
source = "registry+https://github.com/rust-lang/crates.io-index"
''')
        return lock

    def test_a_git_package_is_vendored_with_a_standalone_manifest(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            lock = self.workspace(root)
            written = vendor_git.vendor(lock, root / 'cargo-git', root / 'cargo-vendor')
            self.assertEqual(sorted(path.name for path in written), ['helper-0.1.0', 'widget-0.2.2'])
            widget = root / 'cargo-vendor/widget-0.2.2'
            manifest = generate.tomllib.loads((widget / 'Cargo.toml').read_text())
            self.assertEqual(manifest['package'], {'name': 'widget', 'version': '0.2.2', 'edition': '2021',
                                                   'license': 'Apache-2.0', 'publish': False})
            self.assertNotIn('lints', manifest)
            dependencies = manifest['dependencies']
            # A path dependency of a Git checkout is that repository at that rev, as the lock names it.
            self.assertEqual(dependencies['helper'], {'version': '=0.1.0', 'git': 'https://github.com/example/tool', 'rev': 'dddddddddddddddddddddddddddddddddddddddd'})
            self.assertEqual(dependencies['serde'], {'version': '1.0', 'features': ['derive', 'rc'], 'optional': True})
            self.assertEqual(dependencies['anyhow'], {'version': '1.0'})
            # A Git dependency keeps its source, which the lock names and the vendor directory replaces.
            self.assertEqual(dependencies['gfx'], {'git': 'https://github.com/example/gfx', 'rev': 'eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee', 'features': ['wgsl']})
            self.assertEqual(dependencies['local'], {'package': 'helper', 'version': '=0.1.0', 'git': 'https://github.com/example/tool', 'rev': 'dddddddddddddddddddddddddddddddddddddddd'})
            self.assertEqual(manifest['target']['cfg(target_os = "linux")']['dependencies']['anyhow'], {'version': '1.0'})
            self.assertEqual(manifest['dev-dependencies']['serde'], {'version': '1.0', 'features': ['derive']})
            self.assertEqual(manifest['features'], {'default': [], 'rc': ['dep:serde']})
            self.assertEqual(json.loads((widget / '.cargo-checksum.json').read_text()), {'package': None, 'files': {}})
            self.assertTrue((widget / 'src/lib.rs').is_file())
            self.assertTrue((widget / 'LICENSE-APACHE').is_file())
            self.assertFalse((root / 'cargo-vendor/anyhow-1.0.0').exists(), 'crates.io packages come as archives')

    def test_a_package_missing_from_its_checkout_fails(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            lock = self.workspace(root)
            lock.write_text(lock.read_text().replace('version = "0.2.2"', 'version = "0.9.0"'))
            with self.assertRaisesRegex(ValueError, 'widget 0.9.0 is not in the checkout'):
                vendor_git.vendor(lock, root / 'cargo-git', root / 'cargo-vendor')

    def test_the_generator_and_the_vendoring_agree_on_checkout_directories(self):
        for url in ('https://github.com/zed-industries/zed', 'https://github.com/zed-industries/xim-rs.git'):
            self.assertEqual(generate.git_checkout_dir(url), vendor_git.git_checkout_dir(url))


class NoticeTests(unittest.TestCase):
    def test_the_notices_carry_apache_2_and_every_font_licence(self):
        with tempfile.TemporaryDirectory() as temporary:
            destination = Path(temporary) / 'notices'
            cwd = os.getcwd()
            os.chdir(ROOT)
            try:
                notices.collect(destination, [])
            finally:
                os.chdir(cwd)
            self.assertIn('Apache License', (destination / 'Apache-2.0.txt').read_text())
            fonts = sorted(path.name for path in (destination / 'fonts').glob('*-OFL.txt'))
            self.assertEqual(fonts, ['JetBrainsMono-OFL.txt', 'PlusJakartaSans-OFL.txt', 'Sora-OFL.txt'])
            for font in fonts:
                self.assertIn('SIL OPEN FONT LICENSE Version 1.1', (destination / f'fonts/{font}').read_text())
            self.assertEqual(len(json.loads((destination / 'fonts/instances.json').read_text())['instances']), 6)
            for name in ('Cargo.toml', 'Cargo.lock', 'media_tagger_core.Cargo.toml',
                         'media_tagger_client.Cargo.toml', 'media_tagger_gpui.Cargo.toml'):
                self.assertTrue((destination / name).is_file(), name)
            self.assertFalse((destination / 'bun.lock').exists())


class PackageInputTests(unittest.TestCase):
    def test_the_desktop_entry_starts_the_installed_binary_in_the_release_window_class(self):
        desktop = (ROOT / 'packaging/linux/com.example.mediatagger.desktop').read_text()
        self.assertIn('\nExec=media_tagger\n', desktop)
        self.assertIn('\nStartupWMClass=com.example.mediatagger', desktop)
        self.assertIn('\nIcon=tagrove\n', desktop)
        icons = sorted(path.name for path in (ROOT / 'packaging/linux/icons').glob('*.png'))
        self.assertEqual(icons, ['128x128.png', '16x16.png', '256x256.png', '32x32.png', '512x512.png', '64x64.png'])

    def test_the_appimage_tools_hold_no_tauri_download(self):
        tools = json.loads((ROOT / 'packaging/linux/appimage-tools.json').read_text())
        self.assertFalse([name for name, tool in tools.items() if 'tauri-apps' in tool['url']])
        self.assertEqual(set(tools), {'linuxdeploy-x86_64.AppImage', 'linuxdeploy-plugin-appimage.AppImage',
                                      'runtime-x86_64'})

    def test_the_release_inputs_are_the_gpui_workspace(self):
        for name in ('src-gpui/Cargo.toml', 'src-gpui/Cargo.lock', *(f'src-gpui/{member}/Cargo.toml' for member in
                                                                     workspace_members())):
            self.assertIn(name, verify_release.REQUIRED_INPUTS)
        self.assertFalse([name for name in verify_release.REQUIRED_INPUTS
                          if name.startswith('src-tauri') or name in ('bun.lock', 'package.json', 'bunfig.toml')])

    def run_runtime_check(self, linked, decoders=' V..... libdav1d             dav1d AV1 decoder by VideoLAN (codec av1)'):
        with tempfile.TemporaryDirectory() as temporary:
            bin_dir = Path(temporary)
            scripts = {
                'file': 'echo "$1: ELF 64-bit LSB pie executable, x86-64"',
                'ldd': 'echo "libmpv.so.2 => /lib/libmpv.so.2"\n'
                       'if [[ "$1" == */app ]]; then printf "%s\\n" "$LINKED"; fi',
                'app': 'exit 0', 'ffprobe': 'exit 0',
                'ffmpeg': 'if [[ "$2" == -decoders ]]; then printf "%s\\n" "$DECODERS"; fi',
            }
            for name, body in scripts.items():
                path = bin_dir / name
                path.write_text(f'#!/usr/bin/env bash\n{body}\n')
                path.chmod(0o755)
            return subprocess.run(
                ['bash', str(ROOT / 'packaging/linux/check-runtime.sh'),
                 str(bin_dir / 'app'), str(bin_dir / 'ffmpeg'), str(bin_dir / 'ffprobe')],
                env={**os.environ, 'PATH': f'{bin_dir}:{os.environ["PATH"]}', 'LINKED': linked, 'DECODERS': decoders},
                capture_output=True, text=True)

    def test_the_runtime_check_refuses_a_binary_that_links_gtk_or_webkitgtk(self):
        self.assertEqual(self.run_runtime_check('libc.so.6 => /lib/libc.so.6').returncode, 0)
        for library in ('libgtk-3.so.0', 'libwebkit2gtk-4.1.so.0'):
            result = self.run_runtime_check(f'{library} => /lib/{library}')
            self.assertNotEqual(result.returncode, 0, library)
            self.assertIn('GTK or WebKitGTK', result.stderr)

    def test_the_runtime_check_refuses_an_ffmpeg_without_libdav1d(self):
        # FFmpeg's own av1 decoder works only through a hardware decoder.
        result = self.run_runtime_check('libc.so.6 => /lib/libc.so.6',
                                        decoders=' V....D av1                  Alliance for Open Media AV1')
        self.assertNotEqual(result.returncode, 0)
        self.assertIn('no libdav1d decoder', result.stderr)

    def test_no_packaging_script_negates_a_check_that_set_e_would_ignore(self):
        # `set -e` does not stop on a pipeline negated with `!`, so such a line checks nothing.
        scripts = sorted((ROOT / 'packaging').rglob('*.sh')) + sorted((ROOT / 'scripts').glob('*.sh'))
        self.assertTrue(scripts)
        negated = [f'{path.relative_to(ROOT)}:{number}' for path in scripts
                   for number, line in enumerate(path.read_text().splitlines(), 1)
                   if re.match(r'\s*!\s', line)]
        self.assertEqual(negated, [])

    def test_the_binary_has_the_version_the_packages_carry(self):
        # The packages take `[workspace.package].version` (generate.app_version, export-native.sh,
        # build-appimage.sh); the client and the adapter, whose CARGO_PKG_VERSION the About
        # section shows, inherit it. It is the one version of the repository (ADR 0082).
        self.assertRegex(generate.app_version(ROOT), r'^\d+\.\d+\.\d+$')
        for crate in ('media_tagger_client', 'media_tagger_gpui'):
            manifest = generate.tomllib.loads((ROOT / f'src-gpui/crates/{crate}/Cargo.toml').read_text())
            self.assertEqual(manifest['package']['version'], {'workspace': True}, crate)

    def test_the_docker_builds_fetch_with_every_workspace_member(self):
        # `cargo fetch --locked` runs before the sources are copied, on the manifests alone:
        # every member needs its manifest and a stub target there, or the fetch fails.
        for dockerfile in ('Dockerfile.linux', 'Dockerfile.native'):
            text = (ROOT / dockerfile).read_text()
            fetch = text.index('cargo fetch --manifest-path src-gpui/Cargo.toml --locked')
            for member in workspace_members():
                copy = f'COPY src-gpui/{member}/Cargo.toml ./src-gpui/{member}/'
                self.assertIn(copy, text, dockerfile)
                self.assertLess(text.index(copy), fetch, dockerfile)
            self.assertLess(text.index('touch src-gpui/xtask/src/main.rs'), fetch, dockerfile)

    def test_the_repository_cargo_config_is_only_the_xtask_alias(self):
        # Every cargo below the root reads it, the Flatpak and Docker builds too: no [build],
        # [target], [env] or rustflags (ADR 0065, ADR 0082).
        config = generate.tomllib.loads((ROOT / '.cargo/config.toml').read_text())
        self.assertEqual(config, {'alias': {
            'xtask': 'run --manifest-path src-gpui/Cargo.toml --locked --quiet -p xtask --'}})


class FlatpakSmokeImageTests(unittest.TestCase):
    def test_image_contains_the_inputs_the_lifecycle_script_reads(self):
        script = (ROOT / 'packaging/tests/flatpak-lifecycle.sh').read_text()
        copied = {}
        for line in (ROOT / 'packaging/tests/Dockerfile.flatpak-smoke').read_text().splitlines():
            parts = line.split()
            if len(parts) == 3 and parts[0] == 'COPY' and not parts[1].startswith('--'):
                copied[parts[2]] = parts[1]
        for read in re.findall(r'/inputs/[\w./-]*\.json', script):
            self.assertIn(read, copied)
            self.assertTrue((ROOT / copied[read]).is_file(), copied[read])


class PackageUiSmokeTests(unittest.TestCase):
    """The UI smoke drives the GPUI binary, whose folder dialog is the XDG portal's."""

    def test_the_folder_step_waits_for_the_title_the_gpui_dialog_has(self):
        script = (ROOT / 'packaging/tests/media-ui.py').read_text()
        self.assertIn("FOLDER_DIALOG_TITLE = 'Open Folder'", script)
        self.assertIn("input('focus-name', FOLDER_DIALOG_TITLE)", script)
        self.assertNotIn('Select media folder', script)
        adr = (ROOT / 'docs/adr/0054-gpui-file-dialogs-keep-the-pinned-gpui-titles-and-no-filter.md').read_text()
        self.assertIn('"Open Folder"', adr)

    def test_every_image_that_runs_the_ui_smoke_has_a_portal(self):
        for name in ('Dockerfile.appimage-smoke', 'Dockerfile.appimage-arch', 'Dockerfile.flatpak-smoke'):
            dockerfile = (ROOT / 'packaging/tests' / name).read_text()
            self.assertIn('media-ui.py' if 'appimage' in name else 'packaging/tests', dockerfile, name)
            self.assertIn('xdg-desktop-portal', dockerfile, name)
            self.assertIn('xdg-desktop-portal-gtk', dockerfile, name)
            self.assertIn('dbus-run-session', dockerfile, name)
        for name in ('smoke-appimage.sh', 'flatpak-lifecycle.sh'):
            script = (ROOT / 'packaging/tests' / name).read_text()
            self.assertIn('media-ui.py', script, name)
            self.assertIn('XDG_CURRENT_DESKTOP=GNOME', script, name)
            self.assertIn('dbus-update-activation-environment DISPLAY GDK_BACKEND XDG_CURRENT_DESKTOP', script, name)


class ExportTests(unittest.TestCase):
    def prepare_build_repo(self, root):
        for name in ['.gitignore', 'scripts/privacy-check.py', 'packaging/linux/prepare-source.py']:
            target = root / name
            target.parent.mkdir(parents=True, exist_ok=True)
            shutil.copy(ROOT / name, target)
        for args in [('init', '-q'), ('config', 'user.name', 'Test'),
                     ('config', 'user.email', 'test@example.invalid'), ('add', '.'),
                     ('commit', '-qm', 'fixture')]:
            subprocess.run(['git', '-C', str(root), *args], check=True, capture_output=True)

    def fixture(self, root):
        for name, contents in {'build-manifest.txt': 'format=flatpak\narchitecture=x86_64\ncompile-network=none\nsource-commit=' + 'a'*40 + '\n',
                               'source-commit.txt': 'a'*40 + '\n',
                               'LICENSE': 'license', 'application-source.tar.gz': 'source', 'SOURCE-NOTICE.txt': 'notice',
                               'flatpak-manifest.json': '{}', 'Tagrove-1.0-x86_64.flatpak': 'fixture'}.items():
            (root / name).write_text(contents)
        (root / 'licenses/dependencies').mkdir(parents=True)
        (root / 'licenses/dependencies/index.json').write_text('[{\"fixture\": true}]')
        for name in ['libass/LICENSE', 'dav1d/LICENSE', 'ffmpeg/LICENSE', 'mpv/LICENSE', 'libplacebo/LICENSE',
                     'libplacebo/3rdparty/fast_float/LICENSE-MIT', 'libplacebo/3rdparty/glad/LICENSE',
                     'libplacebo/3rdparty/jinja/LICENSE.txt', 'libplacebo/3rdparty/markupsafe/LICENSE.txt',
                     'appimage/AppImage-runtime.txt', 'appimage/AppImageKit.txt', 'appimage/SOURCES.json']:
            path = root / 'licenses' / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text('fixture notice')
        for name in ['toolchains.json', 'appimage-tools.json']:
            (root / name).write_text('fixture source inventory')
        self.checksums(root)

    def checksums(self, root):
        (root / 'SHA256SUMS').write_text(''.join(f'{hashlib.sha256(path.read_bytes()).hexdigest()}  ./{path.relative_to(root)}\n'
                                               for path in sorted(root.rglob('*')) if path.is_file() and path.name != 'SHA256SUMS'))

    def validate(self, root):
        return subprocess.run(['bash', str(ROOT / 'packaging/linux/validate-export.sh'), 'flatpak', str(root)], capture_output=True)

    def test_export_rejects_corruption_unlisted_files_and_duplicate_bundles(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            self.fixture(root)
            self.assertEqual(self.validate(root).returncode, 0)
            bundle = root / 'Tagrove-1.0-x86_64.flatpak'
            bundle.write_text('corrupted')
            self.assertNotEqual(self.validate(root).returncode, 0)
            self.checksums(root)
            extra = root / 'Tagrove-2.0-x86_64.flatpak'
            extra.write_text('second')
            self.assertNotEqual(self.validate(root).returncode, 0)
            self.checksums(root)
            self.assertNotEqual(self.validate(root).returncode, 0)

    def test_failed_build_preserves_previous_artifacts(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            (root / 'scripts').mkdir()
            shutil.copy(ROOT / 'scripts/build-linux-docker.sh', root / 'scripts')
            previous = root / 'artifacts/linux/flatpak/Tagrove-previous.flatpak'
            previous.parent.mkdir(parents=True)
            previous.write_bytes(b'previous successful package')
            fake_bin = root / 'bin'
            fake_bin.mkdir()
            docker = fake_bin / 'docker'
            docker.write_text('#!/bin/sh\necho docker-build-attempted >&2\nexit 42\n')
            docker.chmod(0o755)
            self.prepare_build_repo(root)
            result = subprocess.run(['bash', str(root / 'scripts/build-linux-docker.sh'), '--format', 'flatpak'],
                                    env=dict(os.environ, PATH=str(fake_bin) + os.pathsep + os.environ['PATH']), capture_output=True)
            self.assertNotEqual(result.returncode, 0)
            self.assertIn(b'docker-build-attempted', result.stderr)
            self.assertEqual(previous.read_bytes(), b'previous successful package')
            self.assertEqual(list((root / 'artifacts').glob('.linux.*')), [])

    def test_native_export_checks_archive_contents_and_architecture(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            self.fixture(root)
            (root / 'Tagrove-1.0-x86_64.flatpak').unlink()
            (root / 'flatpak-manifest.json').unlink()
            (root / 'build-manifest.txt').write_text('format=native\narchitecture=x86_64\nsource-commit=' + 'a'*40 + '\n')
            for fault in [None, 'not-elf', 'symlink', 'extra-file']:
                with self.subTest(fault=fault):
                    with tarfile.open(root / 'Tagrove-1.0-x86_64-native.tar.gz', 'w:gz') as archive:
                        binary = Path('/usr/bin/true').read_bytes() if fault != 'not-elf' else b'not an executable'
                        member = tarfile.TarInfo('./media_tagger')
                        member.mode = 0o755
                        member.size = len(binary)
                        if fault == 'symlink':
                            member.type = tarfile.SYMTYPE
                            member.linkname = '/usr/bin/true'
                        archive.addfile(member, io.BytesIO(binary))
                        archive.add(ROOT / 'packaging/linux/icons/512x512.png', './tagrove.png')
                        archive.add(ROOT / 'packaging/linux/com.example.mediatagger.desktop', './com.example.mediatagger.desktop')
                        if fault == 'extra-file':
                            archive.addfile(tarfile.TarInfo('../unexpected'))
                    self.checksums(root)
                    result = subprocess.run(['bash', str(ROOT / 'packaging/linux/validate-export.sh'),
                                             'native', str(root)], capture_output=True)
                    self.assertEqual(result.returncode == 0, fault is None, result.stderr.decode())

    def test_late_export_failure_restores_all_formats(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            (root / 'scripts').mkdir()
            shutil.copy(ROOT / 'scripts/build-linux-docker.sh', root / 'scripts')
            (root / 'packaging/linux').mkdir(parents=True)
            shutil.copy(ROOT / 'packaging/linux/validate-export.sh', root / 'packaging/linux')
            fixtures = root / 'fixtures'
            for format in ['flatpak', 'appimage']:
                fixture = fixtures / format
                fixture.mkdir(parents=True)
                self.fixture(fixture)
                if format == 'appimage':
                    (fixture / 'Tagrove-1.0-x86_64.flatpak').unlink()
                    (fixture / 'flatpak-manifest.json').unlink()
                    (fixture / 'debian-sources.tsv').write_text('fixture')
                    shutil.copy('/usr/bin/true', fixture / 'Tagrove-1.0-x86_64.AppImage')
                    (fixture / 'build-manifest.txt').write_text('format=appimage\narchitecture=x86_64\nsource-commit=' + 'a'*40 + '\n')
                    (fixture / 'runtime-check.txt').write_text('fixture runtime check')
                    self.checksums(fixture)
                previous = root / 'artifacts/linux' / format / 'previous'
                previous.parent.mkdir(parents=True)
                previous.write_text('original ' + format)
            fake_bin = root / 'bin'
            fake_bin.mkdir()
            docker = fake_bin / 'docker'
            docker.write_text('''#!/bin/bash
case "$1" in
  build)
    if [[ "$*" == *appimage* ]]; then image_id=appimage; else image_id=flatpak; fi
    while [[ $# -gt 0 ]]; do
      if [[ "$1" == --iidfile ]]; then echo "$image_id" > "$2"; break; fi
      shift
    done ;;
  volume) [[ "$2" != create ]] || echo test-volume ;;
  create) if [[ "$*" == *appimage* ]]; then echo appimage; else echo flatpak; fi ;;
  inspect) echo 0 ;;
  cp)
    cp -a "$TEST_FIXTURES/${2%%:*}/." "$3"
    cp "$TEST_PROJECT"/artifacts/.linux.*/context/.release-source/{application-source.tar.gz,source-commit.txt} "$3/"
    sed -i '/^source-commit=/d' "$3/build-manifest.txt"
    echo "source-commit=$(cat "$3/source-commit.txt")" >> "$3/build-manifest.txt"
    (cd "$3" && find . -type f ! -name SHA256SUMS -print0 | sort -z | xargs -0 sha256sum > SHA256SUMS) ;;
esac
exit 0
''')
            docker.chmod(0o755)
            move = fake_bin / 'mv'
            move.write_text('''#!/bin/bash
if [[ "$2" == */artifacts/.linux.*/appimage && "$3" == */artifacts/linux/appimage ]]; then echo rollback-triggered >&2; exit 42; fi
exec /usr/bin/mv "$@"
''')
            move.chmod(0o755)
            self.prepare_build_repo(root)
            result = subprocess.run(['bash', str(root / 'scripts/build-linux-docker.sh')], capture_output=True,
                                    env=dict(os.environ, PATH=str(fake_bin) + os.pathsep + os.environ['PATH'], TEST_FIXTURES=str(fixtures), TEST_PROJECT=str(root)))
            self.assertIn(b'rollback-triggered', result.stderr)
            self.assertNotEqual(result.returncode, 0)
            for format in ['flatpak', 'appimage']:
                output = root / 'artifacts/linux' / format
                self.assertEqual((output / 'previous').read_text(), 'original ' + format)
                self.assertEqual([path.name for path in output.iterdir()], ['previous'])


if __name__ == '__main__':
    unittest.main()
