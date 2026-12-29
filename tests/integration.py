"""Exercise the compiled CLI with an isolated PATH; never invoke real Nix or sudo."""

import json
import pty
import termios
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

BX = Path('bx').resolve()
STUB = r'''
import os, signal, sys
name = os.path.basename(sys.argv[0])
args = sys.argv[1:]
with open(os.environ['TRACE'], 'a') as trace:
    print(name, *args, file=trace)
if name == 'env':
    key, value = args[0].split('=', 1)
    os.environ[key] = value
    os.execvp(args[1], args[1:])
if name == 'git':
    if 'pull' in args:
        assert os.environ['GIT_TERMINAL_PROMPT'] == '0'
    if 'status' in args:
        print('?? new file')
    if os.getenv('PREFIX') and 'rev-parse' in args:
        print('subdir/')
if name == 'update':
    assert os.getcwd() == os.environ['HOME']
    assert args == ['a;b', '$HOME']
if name == 'nix' and args[0] == 'build':
    print('@nix {"action":"msg","level":0,"msg":"building test"}', file=sys.stderr)
    sys.exit(1)
if name == 'interrupt':
    os.kill(os.getpid(), signal.SIGTERM)
'''


class Cli(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.trace = self.root / 'trace'
        self.trace.touch()
        self.env = dict(PATH=temp.name, HOME=temp.name, TRACE=str(self.trace), TMPDIR=temp.name)
        for tool in ('env', 'git', 'update', 'interrupt', 'nix', 'sudo'):
            path = self.root / tool
            path.write_text(f'#!{sys.executable}\n' + STUB)
            path.chmod(0o700)

    def cli(self, *args, stdin='', code=0):
        p = subprocess.run([BX, *args], input=stdin, env=self.env, text=True,
                           capture_output=True, timeout=10)
        self.assertEqual(p.returncode, code, (p.stdout, p.stderr))
        return p

    def test_preview(self):
        text = self.cli('-uy', '--dry-run', '--diff=full', '--keep-since=3d', '--no-systemd-run',
                        '--install-bootloader', '--specialisation=work', '--', '--offline').stdout
        for token in ('--ff-only', 'flake update', '--offline', 'dix diff --diff=full',
                      'specialisation/work', 'NIXOS_INSTALL_BOOTLOADER=1', '+10', '3d', 'store gc'):
            self.assertIn(token, text)
        self.assertNotIn('\x1b', text)
        self.assertEqual(self.trace.read_text(), '')

    def test_reject_input(self):
        for arg in ('--invalid', '--keep=0', '--only=bogus', b'--repo=\xff'):
            self.assertIn('Error:', self.cli(arg, code=2).stderr)
        self.assertIn('Aborted.', self.cli().stdout)
        self.assertEqual(self.trace.read_text(), '')

    def test_decline_staging(self):
        self.cli(stdin='y\nn\n')
        log = self.trace.read_text()
        self.assertIn('status --porcelain', log)
        self.assertNotIn('add .', log)
        self.assertNotIn('nix build', log)

    def test_rebuild_failure(self):
        record = self.root / 'build.jsonl'
        self.env['NH_ROM_LOG'] = str(record)
        p = self.cli('-y', code=1)
        self.assertIn('building test', p.stderr)
        self.assertIn('Finished', p.stderr)
        self.assertNotIn('@nix', p.stderr)
        self.assertTrue((self.root / '.local/state/rom/build-reports-v1.csv').exists())
        event = json.loads(record.read_text())
        self.assertGreaterEqual(event['t'], 0)
        self.assertTrue(event['line'].startswith('@nix '))
        log = self.trace.read_text()
        self.assertIn('add .', log)
        self.assertIn('nix build', log)
        self.assertNotIn('sudo', log)
        self.assertFalse(list(self.root.glob('bx-*')))

    def test_rom_dashboard(self):
        master, slave = pty.openpty()
        self.addCleanup(os.close, master)
        self.addCleanup(os.close, slave)
        termios.tcsetwinsize(slave, (30, 100))
        self.env['TERM'] = 'xterm'
        p = subprocess.run([BX, '--only=rebuild', '-y'], env=self.env,
                           stdin=slave, stdout=slave, stderr=slave, timeout=10)
        self.assertEqual(p.returncode, 1)
        os.set_blocking(master, False)
        output = os.read(master, 16384)
        self.assertIn(b'building test', output)
        self.assertIn(b'Finished', output)
        self.assertNotIn(b'@nix', output)

    def test_rom_disabled(self):
        p = self.cli('-y', '--only=rebuild', '--rom=false', code=1)
        self.assertIn('@nix', p.stderr)
        self.assertNotIn('Finished', p.stderr)
        self.assertNotIn('internal-json', self.trace.read_text())

    def test_not_repo_root(self):
        self.env['PREFIX'] = '1'
        self.cli('-y', code=1)
        self.assertNotIn('pull', self.trace.read_text())

    def test_no_shell(self):
        self.cli('-y', '-r', '~', '--only=update', '--update-command=update a;b $HOME')
        self.assertEqual(self.trace.read_text(), 'update a;b $HOME\n')
        self.cli('-y', '-r', '~', '--only=flake', '--update-command=interrupt', code=143)

    def test_cleanup_order(self):
        self.cli('-y', '--only=cleanup', '--keep=4', '--keep-since=7d')
        self.assertEqual([line.split()[-1] for line in self.trace.read_text().splitlines()],
                         ['true', '+4', '7d', 'gc'])

    def test_rollback_preview(self):
        text = self.cli('-y', '--rollback-to=8', '--dry-run', '--no-systemd-run').stdout
        self.assertIn('system-8-link/bin/switch-to-configuration switch', text)
        self.assertNotIn('store gc', text)
        self.assertEqual(self.trace.read_text(), '')

    def test_color_precedence(self):
        self.env['COLOR'] = 'true'
        self.assertIn('\x1b[', self.cli('--version').stdout)
        self.assertNotIn('\x1b[', self.cli('--color=false', '--version').stdout)
        self.env['COLOR'] = 'false'
        self.assertIn('\x1b[', self.cli('--color=true', '--help').stdout)
        self.assertIn('Unknown shell', self.cli('--completions=sh', code=2).stderr)
        self.assertIn('Unknown step', self.cli('--only=bad', code=2).stderr)

    def test_info(self):
        self.assertIn('BX', self.cli('help').stdout)
        self.assertIn('BX version', self.cli('version').stdout)
        for shell in ('bash', 'fish', 'zsh'):
            self.assertIn('bx', self.cli('--completions', shell).stdout)


if __name__ == '__main__':
    unittest.main()
