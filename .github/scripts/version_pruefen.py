# -*- coding: utf-8 -*-
"""Prüft, ob der Git-Tag und die Version des Programms zusammenpassen.

Die Version steht in `Cargo.toml` unter `[workspace.package]`. Ein Tag `v5.0.0-rc1`
gehört zur Version `5.0.0-rc1`.

Aufruf:  python3 .github/scripts/version_pruefen.py v5.0.0
         python3 .github/scripts/version_pruefen.py --nur-version
"""
from pathlib import Path
import re
import sys


def version_im_code(pfad='Cargo.toml'):
    with open(pfad, encoding='utf-8') as f:
        text = f.read()
    abschnitt = re.search(r'^\[workspace\.package\]\s*$(.*?)(?=^\[|\Z)', text, re.M | re.S)
    if not abschnitt:
        return ''
    m = re.search(r'^version\s*=\s*"([^"]+)"', abschnitt.group(1), re.M)
    return m.group(1) if m else ''


def main():
    if sys.argv[1:] == ['--nur-version']:
        print(version_im_code())
        return 0 if version_im_code() else 1
    tag = sys.argv[1] if len(sys.argv) > 1 else ''
    if tag.startswith('hobokit-'):
        identity = 'crates/versekit-core/hobokit_identity.rs'
        with open(identity, encoding='utf-8') as f:
            source = f.read()
        revision = re.search(r'^pub const HOBOKIT_REVISION: u32 = ([1-9][0-9]*);$', source, re.M)
        product = re.search(r'^pub const HOBOKIT_PRODUCT_VERSION: &str = "([0-9]+\.[0-9]+\.[0-9]+)";$', source, re.M)
        code = version_im_code()
        if revision and code and tag == f'hobokit-{code}-r{revision.group(1)}':
            with open(f'hobokit/releases/{tag[8:]}.md', encoding='utf-8') as notes:
                if not product or notes.readline().rstrip('\n') != f'# HoboKit {product.group(1)}':
                    print('::error::HoboKit release heading must match HOBOKIT_PRODUCT_VERSION.')
                    return 1
            fields = product.group(1).split('.')
            if any(len(x) > 5 or int(x) > 65535 or str(int(x)) != x for x in fields):
                print('::error::Invalid HoboKit product version for the updater.')
                return 1
            if int(revision.group(1)) > 65535:
                print('::error::HoboKit revision exceeds the Windows file version limit.')
                return 1
            current = tuple(map(int, fields))
            technical = (*map(int, code.split('.')), int(revision.group(1)))
            for path in Path('hobokit/releases').glob('*.md'):
                if path.stem == tag[8:]:
                    continue
                previous = re.fullmatch(r'([0-9]+[.][0-9]+[.][0-9]+)-r([0-9]+)', path.stem)
                if not previous:
                    continue
                with path.open(encoding='utf-8') as stream:
                    heading = re.fullmatch(r'# HoboKit ([0-9]+[.][0-9]+[.][0-9]+)', stream.readline().strip())
                if heading and (current <= tuple(map(int, heading[1].split('.')))
                                or technical <= (*map(int, previous[1].split('.')), int(previous[2]))):
                    print(f'::error::Product and technical versions must both advance beyond {path.name}.')
                    return 1
            print(product.group(1))
            return 0
        print('::error::HoboKit tag does not match the workspace version and HOBOKIT_REVISION.')
        return 1
    # A beta release is tagged `beta-v5.7.0-beta.1` and belongs to the version `5.7.0-beta.1`.
    tag = (tag[len('beta-'):] if tag.startswith('beta-v') else tag).lstrip('v')
    code = version_im_code()
    print('Tag: %s · im Code: %s' % (tag or '(keiner)', code))
    if not code:
        print('::error::Keine Version unter [workspace.package] in Cargo.toml gefunden.')
        return 1
    if tag and tag != code:
        print('::error::Tag (%s) und die Version in Cargo.toml (%s) stimmen nicht überein. '
              'Erst die Version anheben, dann taggen.' % (tag, code))
        return 1
    return 0


if __name__ == '__main__':
    sys.exit(main())
