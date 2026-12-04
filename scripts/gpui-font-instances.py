#!/usr/bin/env python3
"""Cut the static font instances of the GPUI interface out of the bundled variable fonts.

The GPUI commit pinned in 'src-gpui/Cargo.toml' loads every face without setting a
variation axis, so it draws a variable font in its default instance only: with nothing
but the variable 'PlusJakartaSans.ttf' every weight is 400 (ADR 0047). This script
writes one static TrueType file for every other weight the interface uses: the 'wght'
axis pinned at that weight and every other axis pinned at its default. The variable sources, their
licences, the instances and the record 'instances.json' all live in
'src-gpui/crates/media_tagger_gpui/assets/fonts/'; 'src/ui/fonts.rs' of that crate
registers the instances next to the variable files.

    python3 scripts/gpui-font-instances.py           write the instances and instances.json
    python3 scripts/gpui-font-instances.py --check   compare, write nothing

'--check' always compares the sources and the committed instances with the checksums in
'instances.json', so a replaced source font or a stale instance fails without fontTools.
With the fontTools version the record names it also builds every instance again and
compares the bytes. Without fontTools, or with another version (its output may differ in
a byte), that part is skipped with a note.
"""
import argparse
from dataclasses import dataclass
import hashlib
from io import BytesIO
import json
from pathlib import Path
import sys

REPO = Path(__file__).resolve().parents[1]
OUTPUT_DIR = 'src-gpui/crates/media_tagger_gpui/assets/fonts'
# The variable fonts and their licences lie next to the instances (epic E22 moved them
# out of the Solid frontend's 'public/fonts').
SOURCE_DIR = OUTPUT_DIR
MANIFEST = 'instances.json'
GENERATOR = 'scripts/gpui-font-instances.py'
WINDOWS_ENGLISH = (3, 1, 0x409)
# The names that say which face of its family a file is: family, subfamily, unique ID,
# full name, PostScript name, typographic family and subfamily, WWS family and subfamily,
# and the PostScript prefix of a variable font's instances.
FACE_NAME_IDS = (1, 2, 3, 4, 6, 16, 17, 21, 22, 25)
FS_SELECTION_BOLD = 1 << 5
FS_SELECTION_REGULAR = 1 << 6
MAC_STYLE_BOLD = 1 << 0
BOLD = 700


@dataclass(frozen=True)
class Instance:
    """One static face: 'weight' on the 'wght' axis of 'source', named 'style'."""
    source: str
    family: str
    weight: int
    style: str

    @property
    def postscript_name(self):
        return f"{self.family.replace(' ', '')}-{self.style.replace(' ', '')}"

    @property
    def full_name(self):
        return f'{self.family} {self.style}'

    @property
    def file(self):
        return f"{self.family.replace(' ', '')}-{self.weight}.ttf"

    def described(self):
        """What the record says about the instance besides its bytes."""
        return {
            'file': self.file,
            'source': f'{SOURCE_DIR}/{self.source}',
            'family': self.family,
            'style': self.style,
            'postscript_name': self.postscript_name,
            'weight': self.weight,
        }


# The weights the interface draws besides 400 ('media_tagger_client/src/theme/tokens.rs',
# design v2, D7 and D8). Plus Jakarta Sans, the interface: 500 (medium), 600 (labels,
# titles, buttons) and 700 (bold: the matched part of a suggestion). Sora, headings and
# the product name: 600. JetBrains Mono: 500 (chips, mono text) and 600 (the dock's
# counter, the labels of the file details). A style is the family's own name for that
# weight. Every variable source has its default instance at 400, the face of weight 400.
INSTANCES = (
    Instance('PlusJakartaSans.ttf', 'Plus Jakarta Sans', 500, 'Medium'),
    Instance('PlusJakartaSans.ttf', 'Plus Jakarta Sans', 600, 'SemiBold'),
    Instance('PlusJakartaSans.ttf', 'Plus Jakarta Sans', 700, 'Bold'),
    Instance('Sora.ttf', 'Sora', 600, 'SemiBold'),
    Instance('JetBrainsMono.ttf', 'JetBrains Mono', 500, 'Medium'),
    Instance('JetBrainsMono.ttf', 'JetBrains Mono', 600, 'SemiBold'),
)
# The licence of each source, copied next to its instances (SIL OFL 1.1, condition 2).
LICENSES = {
    'PlusJakartaSans.ttf': 'PlusJakartaSans-OFL.txt',
    'Sora.ttf': 'Sora-OFL.txt',
    'JetBrainsMono.ttf': 'JetBrainsMono-OFL.txt',
}


class FontToolsMissing(Exception):
    """fontTools is not installed."""


def fonttools_version():
    """The installed fontTools version, or None."""
    try:
        import fontTools
    except ImportError:
        return None
    return fontTools.version


def sha256(data):
    return hashlib.sha256(data).hexdigest()


def location(font, weight):
    """Every axis of 'font' at its default and 'wght' at 'weight'."""
    axes = {axis.axisTag: axis for axis in font['fvar'].axes}
    if 'wght' not in axes:
        raise ValueError('the font has no wght axis')
    low, high = axes['wght'].minValue, axes['wght'].maxValue
    if not low <= weight <= high:
        raise ValueError(f'weight {weight} is outside the wght axis ({low:g} to {high:g})')
    return {tag: float(weight) if tag == 'wght' else axis.defaultValue for tag, axis in axes.items()}


def rename(font, instance):
    """Give a static face names and style bits of its own.

    The bold face is named as the bold of a family of four is (the family and 'Bold').
    Every other weight carries its style in its family name and keeps the plain family
    as the typographic family, the name font matching reads first.
    """
    name = font['name']
    unique_prefix = name.getDebugName(3).rsplit(';', 1)[0]
    name.names = [record for record in name.names if record.nameID not in FACE_NAME_IDS]
    bold = instance.weight == BOLD
    names = {
        1: instance.family if bold else instance.full_name,
        2: 'Bold' if bold else 'Regular',
        3: f'{unique_prefix};{instance.postscript_name}',
        4: instance.full_name,
        6: instance.postscript_name,
    }
    if not bold:
        names |= {16: instance.family, 17: instance.style}
    for name_id, value in names.items():
        name.setName(value, name_id, *WINDOWS_ENGLISH)

    os2 = font['OS/2']
    os2.usWeightClass = instance.weight
    os2.fsSelection &= ~(FS_SELECTION_BOLD | FS_SELECTION_REGULAR)
    os2.fsSelection |= FS_SELECTION_BOLD if bold else FS_SELECTION_REGULAR
    head = font['head']
    head.macStyle = (head.macStyle | MAC_STYLE_BOLD) if bold else (head.macStyle & ~MAC_STYLE_BOLD)


def build(source, instance):
    """The bytes of one static instance of the font file 'source'."""
    try:
        from fontTools.ttLib import TTFont
        from fontTools.varLib import instancer
    except ImportError as error:
        raise FontToolsMissing(str(error)) from error

    # The timestamps of the source are kept, so the same input gives the same bytes.
    font = TTFont(source, recalcTimestamp=False)
    instancer.instantiateVariableFont(
        font,
        location(font, instance.weight),
        inplace=True,
        optimize=True,
        overlap=instancer.OverlapMode.KEEP_AND_SET_FLAGS,
        updateFontNames=False,
    )
    rename(font, instance)
    out = BytesIO()
    font.save(out)
    return out.getvalue()


def source_names():
    return sorted({instance.source for instance in INSTANCES})


def read_sources(repo):
    return {name: (repo / SOURCE_DIR / name).read_bytes() for name in source_names()}


def build_all(repo):
    return {instance.file: build(repo / SOURCE_DIR / instance.source, instance) for instance in INSTANCES}


def manifest_of(sources, built, version):
    """The record of a build; 'sources' and 'built' map a file name to its bytes."""
    return {
        'generator': GENERATOR,
        'fonttools': version,
        'sources': {f'{SOURCE_DIR}/{name}': sha256(data) for name, data in sorted(sources.items())},
        'instances': [
            instance.described() | {'bytes': len(built[instance.file]), 'sha256': sha256(built[instance.file])}
            for instance in INSTANCES
        ],
    }


def write(repo):
    """Build every instance and write it with its licence and the record."""
    version = fonttools_version()
    if version is None:
        raise FontToolsMissing('no module named fontTools')
    built = build_all(repo)
    out = repo / OUTPUT_DIR
    out.mkdir(parents=True, exist_ok=True)
    for file, data in built.items():
        (out / file).write_bytes(data)
    manifest = manifest_of(read_sources(repo), built, version)
    (out / MANIFEST).write_text(json.dumps(manifest, indent=2) + '\n')
    return manifest


def check(repo):
    """The problems of the committed instances, and notes on what was not compared."""
    out = repo / OUTPUT_DIR
    problems, notes = [], []
    try:
        manifest = json.loads((out / MANIFEST).read_text())
    except (OSError, ValueError) as error:
        return [f'{OUTPUT_DIR}/{MANIFEST}: {error}'], notes

    recorded_sources = manifest.get('sources', {})
    if sorted(recorded_sources) != [f'{SOURCE_DIR}/{name}' for name in source_names()]:
        problems.append(f'{MANIFEST} names other sources than the script reads')
    for name, data in read_sources(repo).items():
        if recorded_sources.get(f'{SOURCE_DIR}/{name}') != sha256(data):
            problems.append(f'{SOURCE_DIR}/{name} is not the file the instances were cut from')

    recorded = {entry.get('file'): entry for entry in manifest.get('instances', [])}
    files = {instance.file for instance in INSTANCES}
    committed = {}
    for instance in INSTANCES:
        entry = recorded.get(instance.file, {})
        if {key: entry.get(key) for key in instance.described()} != instance.described():
            problems.append(f'{MANIFEST} does not describe {instance.file} as the script does')
            continue
        try:
            data = (out / instance.file).read_bytes()
        except OSError as error:
            problems.append(f'{OUTPUT_DIR}/{instance.file}: {error}')
            continue
        committed[instance.file] = data
        if sha256(data) != entry.get('sha256') or len(data) != entry.get('bytes'):
            problems.append(f'{OUTPUT_DIR}/{instance.file} differs from its checksum in {MANIFEST}')
    unknown = sorted(str(file) for file in set(recorded) - files)
    if unknown:
        problems.append(f"{MANIFEST} lists instances the script does not make: {', '.join(unknown)}")
    stray = sorted(path.name for path in out.glob('*.ttf') if path.name not in files | set(source_names()))
    if stray:
        problems.append(f"{OUTPUT_DIR} holds font files the script does not make: {', '.join(stray)}")
    for license_file in sorted(set(LICENSES.values())):
        try:
            text = (out / license_file).read_text()
        except (OSError, ValueError) as error:
            problems.append(f'{OUTPUT_DIR}/{license_file}: {error}')
            continue
        if 'SIL OPEN FONT LICENSE Version 1.1' not in text:
            problems.append(f'{OUTPUT_DIR}/{license_file} is not the OFL 1.1 notice of its font')

    version = fonttools_version()
    if version is None:
        notes.append('fontTools is not installed: the instances were not built again')
    elif version != manifest.get('fonttools'):
        notes.append(f"fontTools {version} is installed and the instances were built with "
                     f"{manifest.get('fonttools')}: they were not built again")
    else:
        for file, data in build_all(repo).items():
            if file in committed and committed[file] != data:
                problems.append(f'{OUTPUT_DIR}/{file} is not what the script builds')
    return problems, notes


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__.split('\n\n')[0])
    parser.add_argument('--check', action='store_true', help='compare the committed files and write nothing')
    parser.add_argument('--repo', type=Path, default=REPO)
    args = parser.parse_args(argv)
    try:
        if args.check:
            problems, notes = check(args.repo)
            for note in notes:
                print(f'note: {note}')
            if problems:
                sys.exit('GPUI font instances check failed:\n' + '\n'.join(f'  {problem}' for problem in problems)
                         + f'\nBuild them again with: python3 {GENERATOR}')
            print(f'GPUI font instances check passed: {len(INSTANCES)} instances')
        else:
            for entry in write(args.repo)['instances']:
                print(f"{entry['file']}: {entry['family']} {entry['style']}, weight {entry['weight']}, "
                      f"{entry['bytes']} bytes")
    except FontToolsMissing as error:
        sys.exit(f'GPUI font instances: fontTools is needed to build the instances ({error})')
    except (OSError, ValueError) as error:
        sys.exit(f'GPUI font instances failed: {error}')


if __name__ == '__main__':
    main()
