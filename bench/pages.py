"""Writes the benchmark pages to bench/gen. Deterministic: same pages every time."""
import random, os
r = random.Random(7); D = os.path.join(os.path.dirname(os.path.abspath(__file__)), 'gen'); os.makedirs(D, exist_ok=True)
W = "the of and to in is that it was for on are with as at be this have from or one had by word but not what all were when we there can an your which their said if do will each about how up out them then she many some so these would other into has more her two like him see time could no make than first been its who now people my made over did down only way find use may water long little very after words called just where most know".split()
Z = "天地玄黃宇宙洪荒日月盈昃辰宿列張寒來暑往秋收冬藏閏餘成歲律呂調陽雲騰致雨露結為霜金生麗水玉出崑岡劍號巨闕珠稱夜光果珍李柰菜重芥薑海鹹河淡鱗潛羽翔"
def words(n): return ' '.join(r.choice(W) for _ in range(n))
def han(n): return ''.join(r.choice(Z) for _ in range(n)) + '。'
def page(name, css, body): open(f'{D}/{name}.html', 'w', encoding='utf8').write(f'<!DOCTYPE html><html lang="en"><meta charset="utf-8"><title>{name}</title><style>body{{margin:16px;font:16px/1.5 Arial,sans-serif}}{css}</style><body>{body}</body></html>')
page('text', 'p{margin:1em 0}', ''.join(f'<p>{words(60)} <b>{words(4)}</b> <a href="#">{words(3)}</a> {words(50)} <i>{words(5)}</i>.</p>' + (f'<p>{han(120)}</p>' if i % 3 == 0 else '') for i in range(800)))
def nest(d): return f'<div class="c{r.randrange(40)}">' + (''.join(nest(d - 1) for _ in range(5)) if d else f'<span>{words(2)}</span>') + '</div>'
page('dom', ''.join(f'.c{i}{{padding:{i % 3}px;border-left:1px solid #ccc}}.c{i}>.c{(i * 7) % 40}{{color:#{i:02x}3355}}.c{i} span{{margin-left:{i % 5}px}}' for i in range(40)), ''.join(nest(5) for _ in range(5)))
page('flexgrid', '.g{display:grid;grid-template-columns:repeat(auto-fill,minmax(220px,1fr));gap:12px}.k{display:flex;flex-direction:column;border:1px solid #ddd;border-radius:8px;padding:10px;box-shadow:0 1px 4px rgba(0,0,0,.2)}.h{display:flex;justify-content:space-between;align-items:center;gap:8px}.h i{flex:0 0 28px;height:28px;border-radius:50%;background:linear-gradient(#8cf,#26a)}.b{flex:1}.f{display:flex;flex-wrap:wrap;gap:4px}.f span{background:#eef;padding:1px 6px;border-radius:9px;font-size:12px}', '<div class=g>' + ''.join(f'<div class=k><div class=h><b>{words(2)}</b><i></i></div><div class=b>{words(18)}</div><div class=f>' + ''.join(f'<span>{r.choice(W)}</span>' for _ in range(5)) + '</div></div>' for _ in range(1500)) + '</div>')
page('table', 'table{border-collapse:collapse}td,th{border:1px solid #999;padding:3px 8px}tr:nth-child(even){background:#f3f6fa}', '<table>' + ''.join('<tr>' + ''.join(f'<td>{words(r.randrange(1, 5))}</td>' for _ in range(8)) + '</tr>' for _ in range(2000)) + '</table>')
def article(url='https://en.wikipedia.org/wiki/Rust_(programming_language)'):
    """A saved Wikipedia article (CC BY-SA) with its real style sheets, without scripts and pictures."""
    import re, html, urllib.request
    get = lambda u: urllib.request.urlopen(urllib.request.Request(u, headers={'User-Agent': 'Mozilla/5.0'}), timeout=30).read().decode('utf8')
    if os.path.exists(f'{D}/article.html'): return
    s = get(url); css = [get('https://en.wikipedia.org' + html.unescape(u)) for u in re.findall(r'<link rel="stylesheet" href="([^"]+)"', s)]
    s = re.sub(r'<script.*?</script>|<link [^>]*>|<img [^>]*>', '', s, flags=re.S); css = [re.sub(r'url\((?!["\']?data:)[^)]*\)', 'none', c) for c in css]
    open(f'{D}/article.html', 'w', encoding='utf8').write(s.replace('</head>', ''.join(f'<style>{c}</style>' for c in css) + '</head>'))
article()
