"""Check every generated local HTML link, asset and fragment, without network I/O."""
import argparse
from html.parser import HTMLParser
from pathlib import Path
from urllib.parse import unquote, urlsplit


class Links(HTMLParser):
    def __init__(self, text):
        super().__init__()
        self.ids = set()
        self.links = []
        self.feed(text)

    def handle_starttag(self, tag, attrs):
        for key, value in attrs:
            if key == 'id':
                self.ids.add(value)
            if key in {'href', 'src'} and value:
                self.links.append(value)

    handle_startendtag = handle_starttag


def check(root, base_path=''):
    root = root.resolve()
    pages = {p: Links(p.read_text(encoding='utf-8')) for p in root.rglob('*.html')}
    errors = []
    count = 0
    prefix = '/' + base_path.strip('/') + '/' if base_path.strip('/') else '/'
    for page, parsed in pages.items():
        for link in parsed.links:
            url = urlsplit(link)
            if url.scheme or url.netloc:
                continue
            count += 1
            path = unquote(url.path)
            if path.startswith('/'):
                if not path.startswith(prefix):
                    errors.append(f'{page.relative_to(root)}: outside project prefix: {link}')
                    continue
                target = root / path[len(prefix):]
            else:
                target = page.parent / path if path else page
            target = target.resolve()
            if not target.is_relative_to(root):
                errors.append(f'{page.relative_to(root)}: escapes output: {link}')
                continue
            if target.is_dir():
                target /= 'index.html'
            if not target.is_file():
                errors.append(f'{page.relative_to(root)}: missing file: {link}')
            elif url.fragment and target.suffix == '.html':
                destination = pages.get(target)
                if destination is None or unquote(url.fragment) not in destination.ids:
                    errors.append(f'{page.relative_to(root)}: missing anchor: {link}')
    return len(pages), count, errors


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('site', type=Path)
    parser.add_argument('--base-path', default='')
    args = parser.parse_args()
    if not (args.site / 'index.html').is_file():
        parser.error('site must contain generated index.html')
    pages, count, errors = check(args.site, args.base_path)
    for error in errors:
        print(error)
    print(f'HTML check: {pages} pages, {count} local links/assets, {len(errors)} errors')
    raise SystemExit(bool(errors))
