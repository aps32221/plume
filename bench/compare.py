"""Runs the same page script in Plume, Blink (Edge), Gecko and WebKit, and measures memory.

    python bench/pages.py && python bench/compare.py [page ...]

Needs the playwright package for the other engines. Each number is the best of several
rounds, each round a mean over repeated runs, because the engines round their clocks.
"""
import ctypes as C, ctypes.wintypes as W, json, os, subprocess, sys, tempfile, time
from pathlib import Path
R = Path(__file__).resolve().parent; PLUME = R.parent / 'target/release/plume.exe'; PETREL = R.parent.parent / 'petrel/target/release/petrel.exe'
JS = r'''(() => {
  const best = (n, k, f) => { let m = 1e9; for (let i = 0; i < n; i++) { const a = performance.now(); for (let j = 0; j < k; j++) f(i * k + j); m = Math.min(m, (performance.now() - a) / k); } return +m.toFixed(2); };
  const b = document.body, r = document.documentElement, h = b.innerHTML, o = {};
  const flush = () => b.offsetHeight + b.getBoundingClientRect().height;
  flush();
  o.relayout = best(5, 4, i => { b.style.width = (900 + i % 2 * 60) + 'px'; flush(); });
  b.style.width = '';
  o.restyle = best(5, 4, i => { b.style.fontSize = (15 + i % 2) + 'px'; flush(); });
  b.style.fontSize = ''; flush();
  const p = [...b.querySelectorAll('p,span,td')].find(e => e.firstChild && e.firstChild.nodeType === 3);
  o.small = best(5, 20, i => { p.firstChild.data = i % 2 ? 'one' : 'another'; flush(); });
  o.build = best(5, 2, () => { b.innerHTML = h; flush(); });
  o.height = Math.round(b.offsetHeight); o.nodes = document.getElementsByTagName('*').length;
  return JSON.stringify(o);
})()'''

# ---------- memory of a process and its children ----------
k, ps = C.WinDLL('kernel32', use_last_error=True), C.WinDLL('psapi')
class PE(C.Structure): _fields_ = [('size', W.DWORD), ('u', W.DWORD), ('pid', W.DWORD), ('heap', C.c_void_p), ('m', W.DWORD), ('t', W.DWORD), ('ppid', W.DWORD), ('pri', C.c_long), ('f', W.DWORD), ('exe', C.c_char * 260)]
class MC(C.Structure): _fields_ = [('cb', W.DWORD), ('pf', W.DWORD)] + [(n, C.c_size_t) for n in ('peakws', 'ws', 'a', 'b', 'c', 'd', 'pagefile', 'peakpf', 'private')]
k.CreateToolhelp32Snapshot.restype = k.OpenProcess.restype = W.HANDLE
k.Process32First.argtypes = k.Process32Next.argtypes = [W.HANDLE, C.c_void_p]; k.CloseHandle.argtypes = [W.HANDLE]; ps.GetProcessMemoryInfo.argtypes = [W.HANDLE, C.c_void_p, W.DWORD]
def tree(root):
    s = k.CreateToolhelp32Snapshot(2, 0); e = PE(); e.size = C.sizeof(PE); kids = {}; ok = k.Process32First(s, C.byref(e))
    while ok: kids.setdefault(e.ppid, []).append(e.pid); ok = k.Process32Next(s, C.byref(e))
    k.CloseHandle(s); out = [root]
    for p in out: out += [c for c in kids.get(p, []) if c not in out]
    return out
def private_mb(root):
    n = 0
    for p in tree(root):
        h = k.OpenProcess(0x1010, False, p)
        if not h: continue
        m = MC(); m.cb = C.sizeof(MC)
        if ps.GetProcessMemoryInfo(h, C.byref(m), m.cb): n += m.private
        k.CloseHandle(h)
    return round(n / 2**20, 1)

def plume(f):
    out = subprocess.run([PLUME, 'run', f, '-e', JS, '--size', '1200x800'], capture_output=True, text=True, encoding='utf8', timeout=110).stdout
    r = json.loads(next(l for l in out.splitlines()[::-1] if l.strip().startswith(('{', '"{'))).strip())
    if isinstance(r, str): r = json.loads(r)
    # Memory is taken from the whole browser, as for the others: Petrel with the page open.
    if PETREL.exists():
        with tempfile.TemporaryDirectory() as d:
            for key, pre in ('empty', ''), ('memory', f'open {Path(f).as_uri()}\nload\n'):
                Path(d, 's.txt').write_text(f'size 1200 800\n{pre}wait 2500\nquit\n')
                p = subprocess.Popen([PETREL, '--profile', d, '--script', d + '/s.txt'], stdout=subprocess.DEVNULL); time.sleep(2.2); r[key] = private_mb(p.pid); p.wait()
    r['version'] = '0.1.0'; return r

def main():
    pages = sys.argv[1:] or ['text', 'dom', 'flexgrid', 'table', 'article']; res = {}
    from playwright.sync_api import sync_playwright
    files = {n: R / f'gen/{n}.html' for n in pages}
    res['Plume'] = {n: plume(f) for n, f in files.items()}
    with sync_playwright() as pw:
        for name, kind, opt in (('Blink', pw.chromium, {'channel': 'msedge'}), ('Gecko', pw.firefox, {}), ('WebKit', pw.webkit, {})):
            res[name] = {}
            for n, f in files.items():
                me = set(tree(os.getpid())); br = kind.launch(headless=True, **opt); new = [p for p in tree(os.getpid()) if p not in me]
                try:
                    pg = br.new_page(viewport={'width': 1200, 'height': 800}); empty = private_mb(new[0]); pg.goto(f.as_uri()); time.sleep(1.5)
                    mem = private_mb(new[0]); r = json.loads(pg.evaluate(JS)); r['memory'] = mem; r['empty'] = empty; r['version'] = br.version; res[name][n] = r
                finally: br.close()
    (R / 'out').mkdir(exist_ok=True); (R / 'out/compare.json').write_text(json.dumps(res, indent=1))
    for m in ('relayout', 'restyle', 'small', 'build', 'memory', 'empty', 'height', 'nodes'):
        print(f'\n{m}'); print(' ' * 10 + ''.join(f'{n:>11}' for n in pages))
        for e in res: print(f'{e:10}' + ''.join(f"{res[e][n].get(m, '-'):>11}" for n in pages))
if __name__ == '__main__': main()
