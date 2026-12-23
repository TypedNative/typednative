"""Resolve real source citations without editing Markdown or fenced examples.

GitHub builds link to their actual repository/SHA. Local previews include plain
text source snapshots, not guessed GitHub URLs or a second normative manual.
"""
import csv
import html
import io
import subprocess
from html.parser import HTMLParser
import os
from pathlib import Path, PurePosixPath
import posixpath
import re
from urllib.parse import quote, unquote, urlsplit

ROOT = Path(__file__).resolve().parents[2]
MANUAL = ROOT / 'manual'
SOURCES = {}
PUBLIC_FILES = {
    'README.md', 'RELEASE_NOTES.md', 'Cargo.toml', 'CONTRIBUTING.md', 'SECURITY.md',
    'scripts/phase65/release.pub', 'scripts/phase67/abi.tn', 'scripts/phase67/abi.cpp',
    'scripts/phase66/README.md', 'scripts/gen_locale.cjs', 'third_party/libyaml/README.md', 'third_party/tls/README.md',
}


def source_target(href, source_uri):
    parsed = urlsplit(href)
    if parsed.scheme or parsed.netloc or not parsed.path or parsed.path.startswith('/'):
        return None
    target = (MANUAL / PurePosixPath(source_uri).parent / unquote(parsed.path)).resolve()
    if target.is_relative_to(MANUAL):
        return None
    if not target.is_relative_to(ROOT):
        raise ValueError(f'Manual citation escapes the repository: {href}')
    relative = target.relative_to(ROOT)
    if relative.parts[0] not in {'docs', 'crates', 'tests'} and relative.as_posix() not in PUBLIC_FILES:
        raise ValueError(f'Manual citation is not a public source: {href}')
    if not target.exists():
        raise ValueError(f'Manual citation does not exist: {href}')
    return target, relative.as_posix(), parsed.fragment


def source_url(href, source_uri, output_url, repo_url, source_ref):
    result = source_target(href, source_uri)
    if result is None:
        return href
    target, relative, fragment = result
    if repo_url:
        kind = 'tree' if target.is_dir() else 'blob'
        url = f'{repo_url.rstrip("/")}/{kind}/{quote(source_ref, safe="")}/{quote(relative)}'
        return url + ('#' + fragment if fragment else '')
    asset = 'assets/sources/' + relative + ('/index.txt' if target.is_dir() else '.txt')
    SOURCES[asset] = target
    return posixpath.relpath(asset, str(PurePosixPath(output_url).parent))


class SourceLinks(HTMLParser):
    def __init__(self, source_uri, output_url, repo_url, source_ref):
        super().__init__(convert_charrefs=False)
        self.options = source_uri, output_url, repo_url, source_ref
        self.output = []

    def handle_starttag(self, tag, attrs):
        original = self.get_starttag_text()
        if tag == 'a':
            href = dict(attrs).get('href')
            if href:
                rewritten = source_url(href, *self.options)
                if rewritten != href:
                    original = re.sub(r'\bhref=("[^"]*"|\x27[^\x27]*\x27)',
                                      lambda _: 'href="' + html.escape(rewritten, quote=True) + '"', original, count=1)
        self.output.append(original)

    def handle_startendtag(self, tag, attrs):
        self.output.append(self.get_starttag_text())

    def handle_endtag(self, tag):
        self.output.append(f'</{tag}>')

    def handle_data(self, data):
        self.output.append(data)

    def handle_entityref(self, name):
        self.output.append('&' + name + ';')

    def handle_charref(self, name):
        self.output.append('&#' + name + ';')

    def handle_comment(self, data):
        self.output.append('<!--' + data + '-->')


def rewrite_html(content, source_uri, output_url, repo_url, source_ref):
    parser = SourceLinks(source_uri, output_url, repo_url, source_ref)
    parser.feed(content)
    parser.close()
    return ''.join(parser.output)


def on_config(config):
    # MkDocs cleans site_dir recursively. Check the resolved target before that
    # happens; all documented build/preview outputs live in this workspace target.
    output = Path(config['site_dir']).resolve()
    base = (ROOT / 'target').resolve()
    if output == base or not output.is_relative_to(base):
        raise ValueError('Manual output must be a subdirectory of repository target/')
    repo = os.environ.get('MANUAL_REPO_URL', config.get('repo_url') or '')
    if not repo and os.environ.get('GITHUB_REPOSITORY'):
        name = os.environ['GITHUB_REPOSITORY']
        if not re.fullmatch(r'[\w.-]+/[\w.-]+', name):
            raise ValueError('Invalid GITHUB_REPOSITORY')
        repo = os.environ.get('GITHUB_SERVER_URL', 'https://github.com').rstrip('/') + '/' + name
    if repo:
        if urlsplit(repo).scheme != 'https' or not urlsplit(repo).netloc:
            raise ValueError('Repository URL must be an actual HTTPS repository URL')
        config['repo_url'] = repo.rstrip('/')
        config['repo_name'] = 'Source repository'
        config['edit_uri'] = ''
    if os.environ.get('MANUAL_SITE_URL'):
        config['site_url'] = os.environ['MANUAL_SITE_URL'].rstrip('/') + '/'
    config['extra']['source_ref'] = os.environ.get('MANUAL_SOURCE_REF', os.environ.get('GITHUB_SHA', 'HEAD'))
    return config


def on_pre_build(config):
    SOURCES.clear()


def on_page_content(html, page, config, files):
    return rewrite_html(html, page.file.src_uri, page.url,
                        config.get('repo_url') or '', config['extra']['source_ref'])


def on_post_build(config):
    output = Path(config['site_dir']).resolve()
    for uri, source in SOURCES.items():
        destination = (output / uri).resolve()
        if not destination.is_relative_to(output):
            raise ValueError('Source copy escapes manual output')
        destination.parent.mkdir(parents=True, exist_ok=True)
        if source.is_dir():
            content = 'Repository directory: ' + source.relative_to(ROOT).as_posix() + '\n\n'
            content += '\n'.join(p.name + ('/' if p.is_dir() else '') for p in sorted(source.iterdir())) + '\n'
            destination.write_text(content, encoding='utf-8-sig')
        else:
            # Static hosts may serve .txt without a charset. A BOM keeps the
            # UTF-8 source readable in browsers without requiring server config.
            destination.write_text(source.read_text(encoding='utf-8-sig'), encoding='utf-8-sig')
    (output / '.nojekyll').write_text('', encoding='utf-8')


def api_catalog(stream):
    """Read the compiler's ordered module/declaration/member records."""
    modules = {}
    parent = None
    for module, owner, kind, name, signature, doc in csv.reader(stream, strict=True):
        if kind == 'module':
            if module in modules or not re.fullmatch(r'(core|alloc|std)(\.\w+)+', module):
                raise ValueError(f'Invalid API module {module}')
            modules[module] = (name, [])
            parent = None
            continue
        if not re.fullmatch(r'\w+', name) or not signature:
            raise ValueError(f'Invalid declaration in {module}: {name}')
        entries = modules[module][1]
        item = (name, kind, signature, doc, [])
        if owner:
            if not parent or owner != parent[0] or parent is not entries[-1]:
                raise ValueError(f'Orphan member {module}.{owner}.{name}')
            parent[-1].append(item)
        else:
            entries.append(item)
            parent = item
    if not modules or any(canonical not in modules for canonical, _ in modules.values()):
        raise ValueError('Missing standard library module')
    return modules


def api_body(item):
    _, _, signature, doc, _ = item
    result = '<pre><code>' + html.escape(signature) + '</code></pre>'
    if doc:
        # Comments are data. Never feed embedded HTML or links to Markdown.
        safe = re.sub(r'`([^`\n]+)`', r'<code>\1</code>', html.escape(doc))
        result += '<p>' + safe + '</p>'
    return result


def api_page(module, canonical, entries):
    lines = [f'# {module}', '[All modules](index.md) · [Library guide](../09-stdlib.md)']
    if module != canonical:
        lines.append(f'Compatibility import for [{canonical}]({canonical}.md).')
    elif not entries:
        lines.append('No source-level exports. See the [prelude and types](../02-types.md).')
    else:
        lines.append(f'```tn\nimport {module};\n```')
        categories = {'Types and extensions': [], 'Constants and globals': [], 'Functions': []}
        for entry in entries:
            category = {'Function': 'Functions', 'Constant': 'Constants and globals',
                        'Variable': 'Constants and globals'}.get(entry[1], 'Types and extensions')
            categories[category].append(entry)
        for title, group in categories.items():
            if not group:
                continue
            lines.append('## ' + title)
            for entry in group:
                name, kind, _, _, members = entry
                block = [f'<section class="tn-api"><h3 id="api-{name}">'
                         f'<a href="#api-{name}">{name}</a></h3>', api_body(entry)]
                for member in members:
                    anchor = f'api-{name}-{member[1].lower()}-{member[0]}'
                    block.append(f'<h4 id="{anchor}"><a href="#{anchor}">{member[0]}</a></h4>')
                    block.append(api_body(member))
                lines.append('\n'.join(block + ['</section>']))
    return '\n\n'.join(lines) + '\n'


def on_files(files, config):
    from mkdocs.structure.files import File
    # Use the same AST, embedded sources and comment reader as typednative-lsp.
    data = subprocess.check_output(
        ['cargo', 'run', '--locked', '--quiet', '-p', 'analysis', '--example', 'stdlib_reference'],
        cwd=ROOT)
    modules = api_catalog(io.StringIO(data.decode('utf-8'), newline=''))
    nav = next(section['API reference'] for section in config.nav if 'API reference' in section)
    del nav[1:]  # A live rebuild may reuse the same configuration.
    index = files.get_file_from_path('api/index.md')
    intro = (MANUAL / 'api/index.md').read_text(encoding='utf-8')
    listing = []
    for layer in ('core', 'alloc', 'std'):
        pages = []
        listing.extend([f'\n## {layer}\n', '| Module | Exports | Members |', '| --- | ---: | ---: |'])
        for module, (canonical, entries) in modules.items():
            if not module.startswith(layer + '.'):
                continue
            source = f'api/{module}.md'
            files.append(File.generated(config, source, content=api_page(module, canonical, entries)))
            pages.append({module: source})
            count = sum(len(e[-1]) for e in entries)
            exports = len(entries) if module == canonical else f'Alias of `{canonical}`'
            listing.append(f'| [{module}]({module}.md) | {exports} | {count} |')
        nav.append({layer: pages})
    index.content_string = intro + '\n'.join(listing) + '\n'
    return files
