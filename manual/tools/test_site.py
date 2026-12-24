"""Safety/format regressions for the documentation renderer, with no compiler work."""
import importlib.util
import io
import re
from pathlib import Path
import unittest
import tempfile

SPEC = importlib.util.spec_from_file_location('manual_site', Path(__file__).with_name('site_hooks.py'))
site = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(site)
CHECK_SPEC = importlib.util.spec_from_file_location('manual_links', Path(__file__).with_name('check_site.py'))
checker = importlib.util.module_from_spec(CHECK_SPEC)
CHECK_SPEC.loader.exec_module(checker)


class ApiReference(unittest.TestCase):
    def test_members_and_escaped_source(self):
        source = ('std.demo,,module,std.demo,,\n'
                  'std.demo,,Struct,Box,export struct Box<T>,<script>alert(1)</script>\n'
                  'std.demo,Box,Method,get,function get(read self): T,Read value\n')
        catalog = site.api_catalog(io.StringIO(source))
        page = site.api_page('std.demo', *catalog['std.demo'])
        self.assertIn('id="api-Box-method-get"', page)
        self.assertIn('Box&lt;T&gt;', page)
        self.assertNotIn('<script>', page)
        self.assertIn('Read value', page)

    def test_invalid_catalog(self):
        module = 'std.demo,,module,std.demo,,\n'
        for data in ('', module * 2, module + 'std.demo,Box,Method,get,get(),\n',
                     'std.old,,module,std.missing,,\n'):
            with self.subTest(data=data), self.assertRaises(ValueError):
                site.api_catalog(io.StringIO(data))


class PublicDocumentation(unittest.TestCase):
    def test_readme_uses_the_compiled_example(self):
        readme = (site.ROOT / 'README.md').read_text(encoding='utf-8')
        example = (site.MANUAL / 'examples/hello.tn').read_text(encoding='utf-8')
        self.assertIn('```tn\n' + example.rstrip() + '\n```', readme)

    def test_first_project_matches_release_and_readme(self):
        readme = (site.ROOT / 'README.md').read_text(encoding='utf-8')
        guide = (site.MANUAL / 'tutorials/getting-started.md').read_text(encoding='utf-8')
        notes = (site.ROOT / 'RELEASE_NOTES.md').read_text(encoding='utf-8')
        blocks = re.findall(r'```sh\n(.*?)```', guide, re.S)
        standalone = blocks.pop(0)
        self.assertEqual(standalone,
                         'tn doctor\ntn init hello\ncd hello\ntn check\ntn run\ntn test\ntn build -O2\n')
        self.assertEqual(blocks, [
            'tn --version\ntn init hello\ncd hello\ntn check src/main.tn\ntn run src/main.tn\n',
            'tn run src/main.tn\n',
            'tn build -O2 --no-gc src/main.tn -o hello.exe\n./hello.exe\n',
            'tn test tests.tn\n',
        ])
        self.assertIn(standalone, readme)
        self.assertIn(standalone, notes)
        self.assertIn("releases/tag/v0.0.2", readme)
        self.assertIn(blocks[2], notes)
        self.assertIn(re.findall(r'```tn\n(.*?)```', guide, re.S)[1], notes)
        for page in (readme, guide, (site.MANUAL / 'index.md').read_text(encoding='utf-8')):
            self.assertNotIn('cargo build', page)

    def test_learning_path_covers_lessons_and_labs_once_in_order(self):
        course = site.MANUAL / 'tutorial'
        index = (course / 'README.md').read_text(encoding='utf-8')
        nav = (site.ROOT / 'mkdocs.yml').read_text(encoding='utf-8')
        lessons = sorted(course.glob('[0-9]*.md'))
        self.assertEqual([int(p.name[:2]) for p in lessons], list(range(1, 14)))
        order = []
        for i, lesson in enumerate(lessons):
            text = lesson.read_text(encoding='utf-8')
            self.assertIn(f']({lesson.name})', index)
            self.assertIn('[Learning path](README.md)', text)
            if i:
                self.assertIn(f'[Previous lesson]({lessons[i-1].name})', text)
            if i + 1 < len(lessons):
                self.assertIn(f']({lessons[i+1].name})', text)
            order.append('tutorial/' + lesson.name)
            for lab in re.findall(r'\]\(\.\./tutorials/([\w-]+\.md)\)', text):
                self.assertIn(f'](../tutorials/{lab})', index)
                body = (site.MANUAL / 'tutorials' / lab).read_text(encoding='utf-8')
                self.assertIn(f'](../tutorial/{lesson.name})', body)
                order.append('tutorials/' + lab)
        self.assertEqual(len(set(order)), 19)
        self.assertEqual(re.findall(r': (tutorials?/[\w-]+\.md)$', nav, re.M),
                         ['tutorials/installation.md', 'tutorials/getting-started.md',
                          'tutorial/README.md', *order])

    def test_course_uses_the_executed_programs_and_expected_output(self):
        course = site.MANUAL / 'tutorial'
        examples = course / 'examples'
        for lesson in sorted(course.glob('[0-9]*.md')):
            with self.subTest(lesson=lesson.name):
                text = lesson.read_text(encoding='utf-8')
                if lesson.stem == '08-modules':
                    files = ['package/src/greeting.tn', 'package/src/main.tn', 'tests.tn']
                    self.assertIn((examples / 'package/package.tn.json').read_text().strip(), text)
                    self.assertIn('tn test tests.tn', text)
                else:
                    files = [lesson.stem[3:] + '.tn']
                for file in files:
                    source = (examples / file).read_text(encoding='utf-8').rstrip()
                    self.assertIn('```tn\n' + source + '\n```', text)
                output = 'package/main.expected' if len(files) > 1 else files[0].replace('.tn', '.expected')
                expected = (examples / output).read_text(encoding='utf-8').rstrip()
                self.assertIn('```text\n' + expected + '\n```', text)

    def test_example_projects_have_documented_commands_and_downloadable_sources(self):
        projects = site.MANUAL / 'projects'
        page = (projects / 'index.md').read_text(encoding='utf-8')
        for manifest in projects.glob('*/package.tn.json'):
            name = manifest.parent.name
            with self.subTest(template=name):
                self.assertIn(f'`tn init --template {name} ', page)
                for file in ['package.tn.json', 'src/main.tn', 'src/logic.tn', 'src/main_test.tn']:
                    self.assertTrue((manifest.parent / file).is_file())
                    self.assertIn(f']({name}/{file})', page)
        self.assertEqual({p.parent.name for p in projects.glob('*/package.tn.json')},
                         {'cli', 'json', 'vectors'})

    def test_tutorial_run_commands_and_output(self):
        pages = sorted((site.MANUAL / 'tutorials').glob('*.md'))
        lessons = [p for p in pages if p.stem not in ('getting-started', 'installation')]
        self.assertGreaterEqual(len(lessons), 6)
        for lesson in lessons:
            with self.subTest(lesson=lesson.name):
                text = lesson.read_text(encoding='utf-8')
                files = re.findall(r'<!-- example: (examples/\S+\.tn) -->', text)
                source = site.MANUAL / files[-1]
                self.assertIn(f'```sh\ntn run {source.name}\n```', text)
                output = source.with_suffix('.expected').read_text(encoding='utf-8')
                self.assertIn('```text\n' + output.rstrip('\n') + '\n```', text)

    def test_standalone_release_walkthrough(self):
        notes = (site.ROOT / 'RELEASE_NOTES.md').read_text(encoding='utf-8')
        guide = (site.MANUAL / 'tutorials/getting-started.md').read_text(encoding='utf-8')
        expected = re.search(r'```sh\n(.*?)```', guide, re.S).group(1)
        candidate, legacy = notes.split('## TypedNative v0.0.1 Developer Preview', 1)
        self.assertIn('```sh\n' + expected + '```', candidate)
        self.assertIn('### Verify before extracting', legacy)
        self.assertIn('### Update or remove', legacy)

    def test_candidate_assets_and_upgrade(self):
        import json
        inventory = site.ROOT / 'docs/status/phase-70-acc2c14.json'
        assets = json.loads(inventory.read_bytes())['artifacts']
        guide = (site.MANUAL / 'tutorials/installation.md').read_text(encoding='utf-8')
        migration = (site.MANUAL / 'migration.md').read_text(encoding='utf-8')
        notes = (site.ROOT / 'RELEASE_NOTES.md').read_text(encoding='utf-8')
        for name in assets:
            with self.subTest(asset=name):
                self.assertIn(f'`{name}`', guide)
                if name.endswith('.vsix') or name.startswith('tn-sdk-'):
                    self.assertIn(f'`{name}`', notes)
                if name.startswith('tn-sdk-'):
                    self.assertIn(f'{name} update --version v0.0.2', migration)
                    self.assertIn(f'{name} uninstall', migration)
        self.assertIn('tn sdk use 0.0.1', migration)
        self.assertIn('tn +0.0.2 --version', migration)

    def test_sdk_verification_uses_release_key(self):
        notes = (site.ROOT / 'RELEASE_NOTES.md').read_text(encoding='utf-8')
        key = (site.ROOT / 'scripts/phase65/release.pub').read_text().splitlines()[1]
        self.assertIn(f'minisign -V -H -P {key} -m SHA256SUMS -x SHA256SUMS.minisig', notes)

    def test_private_launch_guards_and_issue_forms(self):
        import xml.etree.ElementTree as ET
        import yaml
        github = site.ROOT / '.github'
        manual = yaml.safe_load((github / 'workflows/manual.yml').read_text(encoding='utf-8'))
        jobs = manual['jobs']
        steps = jobs['build']['steps']
        configure = next(s for s in steps if s.get('uses', '').startswith('actions/configure-pages@'))
        for step in (configure, jobs['deploy']):
            self.assertIn("github.event.repository.visibility == 'public'", step['if'])
            self.assertIn("vars.TN_PUBLISH_PAGES == 'true'", step['if'])
        forms = github / 'ISSUE_TEMPLATE'
        for name in ('bug', 'feature', 'docs'):
            form = yaml.safe_load((forms / (name + '.yml')).read_text(encoding='utf-8'))
            self.assertTrue(form['name'] and form['description'])
            fields = [f for f in form['body'] if f['type'] != 'markdown']
            self.assertEqual(len({f['id'] for f in fields}), len(fields))
            self.assertTrue(any(f.get('validations', {}).get('required') for f in fields))
        config = yaml.safe_load((forms / 'config.yml').read_text(encoding='utf-8'))
        self.assertTrue(config['blank_issues_enabled'])
        self.assertTrue(any(link['url'].endswith('/SECURITY.md') for link in config['contact_links']))
        for name in ('license', 'preview'):
            svg = ET.parse(github / 'badges' / (name + '.svg')).getroot()
            self.assertTrue(svg.attrib['aria-label'])

    def test_entry_point_links(self):
        for name in ('README.md', 'RELEASE_NOTES.md', 'CONTRIBUTING.md', 'SECURITY.md', 'manual/README.md'):
            source = site.ROOT / name
            for link in re.findall(r'\]\(([^)]+)\)', source.read_text(encoding='utf-8')):
                if link.startswith('https://'):
                    continue
                path = (source.parent / link.split('#')[0]).resolve()
                with self.subTest(source=name, link=link):
                    self.assertTrue(path.is_relative_to(site.ROOT) and path.exists())


class SourceReferences(unittest.TestCase):
    def test_only_reviewed_extra_sources_are_exposed(self):
        for path in site.PUBLIC_FILES:
            self.assertEqual(site.source_target('../' + path, 'index.md')[1], path)
        for path in ('scripts/build-env.ps1', 'third_party/tls/manifest.json', '.env'):
            with self.assertRaisesRegex(ValueError, 'not a public source'):
                site.source_target('../' + path, 'index.md')

    def test_html_links_change_without_touching_code(self):
        content = '<pre><code>[rule](../docs/DESIGN.md)</code></pre><a href="../docs/DESIGN.md#model">rule</a>'
        result = site.rewrite_html(content, '01-syntax.md', '01-syntax.html', 'https://github.com/example/project', 'abc123')
        self.assertIn('<code>[rule](../docs/DESIGN.md)</code>', result)
        self.assertIn('https://github.com/example/project/blob/abc123/docs/DESIGN.md#model', result)

    def test_local_preview_uses_existing_source_copy_under_project_prefix(self):
        result = site.rewrite_html('<a href="../../docs/DESIGN.md#anything">spec</a>',
                                   'tutorials/basics.md', 'tutorials/basics.html', '', 'HEAD')
        self.assertIn('../assets/sources/docs/DESIGN.md.txt', result)
        self.assertNotIn('#anything', result)

    def test_internal_html_links_and_escaped_code_remain_unchanged(self):
        content = '<a href="../02-types.html#22-integers-floats-and-conversions">types</a><pre>&lt;a href="../docs/DESIGN.md"&gt;</pre>'
        self.assertEqual(content, site.rewrite_html(content, 'tutorials/basics.md', 'tutorials/basics.html', '', 'HEAD'))

    def test_query_and_fragment_on_external_links_are_not_reencoded(self):
        content = '<a href="https://example.org/?x=1&amp;y=2#part">external</a>'
        self.assertEqual(content, site.rewrite_html(content, '01-syntax.md', '01-syntax.html', '', 'HEAD'))

    def test_repository_tree_links_are_not_blob_links(self):
        result = site.rewrite_html('<a href="../tests/">fixtures</a>', '01-syntax.md', '01-syntax.html',
                                   'https://github.com/example/project', 'HEAD')
        self.assertIn('/tree/HEAD/tests', result)

    def test_private_and_outside_repository_files_are_rejected(self):
        for target in ('../.git/config', '../../private.txt'):
            with self.assertRaises(ValueError):
                site.rewrite_html(f'<a href="{target}">bad</a>', '01-syntax.md', '01-syntax.html', '', 'HEAD')


class GeneratedLinks(unittest.TestCase):
    def test_preview_source_is_utf8_and_output_cleanup_is_bounded(self):
        with self.assertRaises(ValueError):
            site.on_config({'site_dir': str(site.ROOT)})
        with self.assertRaises(ValueError):
            site.on_config({'site_dir': str(site.ROOT / 'target')})
        with tempfile.TemporaryDirectory(prefix='manual-source-', dir=site.ROOT / 'target') as scratch:
            saved = site.SOURCES.copy()
            try:
                site.SOURCES.clear()
                site.SOURCES['assets/sources/design.txt'] = site.ROOT / 'docs/DESIGN.md'
                site.on_post_build({'site_dir': scratch})
                copied = Path(scratch, 'assets/sources/design.txt')
                self.assertTrue(copied.read_bytes().startswith(b'\xef\xbb\xbf'))
                self.assertEqual(copied.read_text(encoding='utf-8-sig'),
                                 (site.ROOT / 'docs/DESIGN.md').read_text(encoding='utf-8-sig'))
            finally:
                site.SOURCES.clear()
                site.SOURCES.update(saved)

    def test_missing_files_fragments_and_project_prefix_are_errors(self):
        # Keep even this small scratch tree under the workspace's build output.
        root = site.ROOT / 'target'
        root.mkdir(exist_ok=True)
        with tempfile.TemporaryDirectory(prefix='manual-links-', dir=root) as scratch:
            output = Path(scratch)
            (output / 'index.html').write_text('<h1 id="ok">Title</h1><a href="/manual/index.html#ok">ok</a>', encoding='utf-8')
            self.assertEqual(checker.check(output, '/manual/')[2], [])
            for link in ('missing.html', '#missing', '/wrong/index.html', '../outside.html'):
                (output / 'index.html').write_text(f'<a href="{link}">bad</a>', encoding='utf-8')
                self.assertEqual(len(checker.check(output, '/manual/')[2]), 1, link)


if __name__ == '__main__':
    unittest.main()
