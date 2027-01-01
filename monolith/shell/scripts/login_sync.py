#!/usr/bin/env python3
"""Monolith's login screen follows the desktop. Writes to /var/lib/monolith/login (made by the
installer, owned by you, readable by SDDM; nothing happens without it):
  wallpaper.jpg     the wallpaper, blurred and scaled down (the greeter shows it as it is: no
                    shader, so it looks the same with software rendering)
  face.png          your picture, round
  theme.conf.user   colours, font, light or dark, your login name (the theme's theme.conf.user
                    links here; SDDM reads it over theme.conf)
  wallpaper-mono.jpg  the same in greys (the Monochrome look)
  backdrop.jpg      soft light in your colours (the Colours look); backdrop-black.jpg (Black)
Called by the shell (core/LoginSync.qml) when any of it changes:
  login_sync.py WALLPAPER AVATAR FONT MODE key=#rrggbb ... look=LOOK animated=true|false
                blur=none|soft|strong layout=center|left|right clock=big|small|off date= showface= power=
                session=true|false sessionname=true|false autoenter=true|false nopass=USER... shape=pill|rounded|square dim=0..100 greeting=TEXT
                design=WORD partNAME=true|false (a design's own parts, PARTS below) keymap=us ours=SESSION...
LOOK (Settings, or the installer's login screen menu): wallpaper, mono, colours or black.
WALLPAPER is a still picture (a live one's frame). Work already done is skipped (a stamp per part)."""
import os, sys, pwd, subprocess

D = os.environ.get('MONOLITH_LOGIN_DIR', '/var/lib/monolith/login')
if not os.path.isdir(D) or not os.access(D, os.W_OK):
    sys.exit(0)
try:
    from PIL import Image, ImageFilter, ImageOps, ImageDraw
except ImportError:
    Image = None

args = sys.argv[1:] + [''] * 4
wall, avatar, font, mode = args[:4]
colors = dict(a.split('=', 1) for a in args[4:] if '=' in a)
wall = wall[7:] if wall.startswith('file://') else wall
avatar = avatar[7:] if avatar.startswith('file://') else avatar


def stamp_ok(name, key):
    try:
        return open(f'{D}/.{name}.stamp').read() == key
    except OSError:
        return False


def stamp(name, key):
    with open(f'{D}/.{name}.stamp', 'w') as f:
        f.write(key)


def key_of(path, *extra):
    try:
        st = os.stat(path)
    except OSError:
        return ''
    return '|'.join([path, str(st.st_mtime_ns), str(st.st_size), *extra])


def save(img, name, **kw):
    tmp = f'{D}/.{name}.tmp'
    img.save(tmp, format='PNG' if name.endswith('.png') else 'JPEG', **kw)
    os.chmod(tmp, 0o644)
    os.replace(tmp, f'{D}/{name}')


# the wallpaper, blurred: scaled to 1280 across (blurred, more pixels show nothing), the blur as
# strong as the lock screen's
have_wall = os.path.exists(f'{D}/wallpaper.jpg')
# (how soft: Settings → Login screen → Blur; strong as it always was)
blur = colors.get('blur', 'strong')
blur = blur if blur in ('none', 'soft', 'strong') else 'strong'
k = key_of(wall, 'v2', blur)
if Image and k and not (stamp_ok('wallpaper', k) and have_wall):
    try:
        im = ImageOps.exif_transpose(Image.open(wall)).convert('RGB')
        # (sharp: as many pixels as a big screen shows; blurred, more show nothing)
        im.thumbnail((2560, 2560) if blur == 'none' else (1280, 1280), Image.LANCZOS)
        if blur != 'none':
            im = im.filter(ImageFilter.GaussianBlur(radius=max(12, im.width // 48) if blur == 'strong' else max(4, im.width // 160)))
        save(im, 'wallpaper.jpg', quality=90)
        # (Monochrome: in greys, a touch darker and flatter so the white text stays clear)
        save(ImageOps.autocontrast(ImageOps.grayscale(im), cutoff=2).point(lambda v: int(v * 0.82)).convert('RGB'), 'wallpaper-mono.jpg', quality=90)
        stamp('wallpaper', k)
        have_wall = True
    except Exception as e:
        print(f'login_sync: wallpaper: {e}', file=sys.stderr)

# your colours as soft light: a few big glows of the accent and its neighbours over the background,
# blurred together (Colours); the same, dim, over black (Black). Small and blurred: shown scaled up
def hexrgb(v, d):
    v = colors.get(v, d)
    try:
        return tuple(int(v[i:i + 2], 16) for i in (1, 3, 5))
    except Exception:
        return tuple(int(d[i:i + 2], 16) for i in (1, 3, 5))


def backdrop(base, glows, strength):
    im = Image.new('RGB', (480, 270), base)
    d = ImageDraw.Draw(im, 'RGBA')
    for (cx, cy, r, col) in glows:
        d.ellipse((cx - r, cy - r, cx + r, cy + r), fill=col + (int(255 * strength),))
    return im.filter(ImageFilter.GaussianBlur(radius=60)).resize((1280, 720), Image.BICUBIC)


ck = '|'.join(colors.get(n, '') for n in ('primary', 'accent2', 'accent3', 'surface')) + '|v2'
have_backdrop = os.path.exists(f'{D}/backdrop.jpg')
if Image and not (stamp_ok('backdrop', ck) and have_backdrop):
    try:
        a1, a2, a3 = hexrgb('primary', '#c6bfff'), hexrgb('accent2', '#4a4372'), hexrgb('accent3', '#3d3a56')
        surf = hexrgb('surface', '#131318')
        glows = [(90, 70, 95, a1), (400, 80, 110, a2), (260, 250, 120, a3), (440, 245, 60, a1)]
        save(backdrop(surf, glows, 0.6), 'backdrop.jpg', quality=92)
        save(backdrop((4, 4, 6), [(130, 230, 170, a1), (380, 40, 120, a2)], 0.32), 'backdrop-black.jpg', quality=92)
        stamp('backdrop', ck)
        have_backdrop = True
    except Exception as e:
        print(f'login_sync: backdrop: {e}', file=sys.stderr)

# your picture, round (the greeter has no mask to round it with)
# (made again when the file itself is gone though its stamp says done: taken away while there was
# no picture, it never came back, and the login screen showed none)
have_face = os.path.exists(f'{D}/face.png')
k = key_of(avatar, 'v1')
if Image and k and not (stamp_ok('face', k) and have_face):
    try:
        im = ImageOps.fit(ImageOps.exif_transpose(Image.open(avatar)).convert('RGBA'), (512, 512), Image.LANCZOS)
        mask = Image.new('L', (2048, 2048), 0)
        ImageDraw.Draw(mask).ellipse((0, 0, 2047, 2047), fill=255)
        im.putalpha(mask.resize((512, 512), Image.LANCZOS))
        save(im, 'face.png')
        stamp('face', k)
        have_face = True
    except Exception as e:
        print(f'login_sync: picture: {e}', file=sys.stderr)
elif not k and have_face:
    os.remove(f'{D}/face.png')
    try:
        os.remove(f'{D}/.face.stamp')
    except OSError:
        pass
    have_face = False


# the font, only when SDDM can see it (installed for everyone, not only in your home)
def system_font(name):
    if not name:
        return ''
    try:
        out = subprocess.run(['fc-list', '--format', '%{family}\t%{file}\n'], capture_output=True, text=True, timeout=10).stdout
    except Exception:
        return ''
    home = os.path.expanduser('~')
    for line in out.splitlines():
        fams, _, path = line.partition('\t')
        if name in [f.strip() for f in fams.split(',')] and not path.startswith(home):
            return name
    return ''


# (quoted: SDDM reads the file as an INI file, where a comma would make a value a list)
def quoted(v):
    return '"' + v.replace('\\', '\\\\').replace('"', '\\"') + '"'


lines = ['[General]', f'mode={"light" if mode == "light" else "dark"}', f'user={pwd.getpwuid(os.getuid()).pw_name}']
f = system_font(font)
if f:
    lines.append(f'font={f}')
if have_wall:
    lines.append(f'background={D}/wallpaper.jpg')
    if os.path.exists(f'{D}/wallpaper-mono.jpg'):
        lines.append(f'backgroundMono={D}/wallpaper-mono.jpg')
if have_backdrop:
    lines.append(f'backdrop={D}/backdrop.jpg')
    lines.append(f'backdropBlack={D}/backdrop-black.jpg')
look = colors.get('look', 'wallpaper')
# (a picture of your own is shown as the wallpaper is: the shell sends it in the wallpaper's place)
lines.append(f'look={look if look in ("wallpaper", "mono", "colours", "black") else "wallpaper"}')
lines.append(f'animated={"false" if colors.get("animated") == "false" else "true"}')
lines.append(f'hour12={"true" if colors.get("hour12") == "true" else "false"}')
if have_face:
    lines.append(f'face={D}/face.png')
# how it's laid out (Settings → Lock & login → Login screen): only the words the theme knows
# (a design's own parts, each a switch: the theme shows one unless it's "false")
PARTS = ('Others', 'Hint',                              # everyone: the other accounts' cards, the small line under a name
         'Title', 'Pictures', 'Says', 'SameKeys',       # whereto: "Where to?", the small pictures, the line under a name, "the same in all"
         'Scene', 'Slab', 'Line',                       # monolith: the desert and moon, the slab, the line under the password
         'Ground', 'Labels',                            # panels: the dark ground between them, the words on the power buttons
         'Stub', 'Barcode', 'Band', 'Fields',           # ticket: its stub, the barcode, the dark band, passenger/date/leaves/keys
         'Sheet', 'Grid', 'Frame', 'Measures',          # plan: the flat sheet, its grid, its frame, the measuring lines
         'Tiles', 'Dust', 'Sunset',                     # slab: the wallpaper breaking up, the specks, its own colours (dunes' too)
         'Grains', 'Wind', 'Stars', 'Logo',             # dunes: the wallpaper turning to sand, the sand in the wind, the falling stars, the logo
         'Rings', 'Seconds',                            # orbit: the two rings, the sixty marks
         'Brand', 'Edge',                               # split: the word Monolith, the accent line down the panel's edge
         'TwoTone',                                     # poster: the minutes in your accent
         'TopBar',                                      # card: the line along the top
         'Lines', 'Header')                             # terminal: the screen's lines, its first line
for name, allowed in (('design', ('plain', 'orbit', 'split', 'poster', 'card', 'terminal', 'everyone', 'whereto', 'monolith', 'panels', 'ticket', 'plan', 'slab', 'dunes')), ('layout', ('center', 'left', 'right')), ('clock', ('big', 'small', 'off')), ('shape', ('pill', 'rounded', 'square')),
                      ('date', ('true', 'false')), ('showface', ('true', 'false')), ('power', ('true', 'false')), ('session', ('true', 'false')), ('sessionname', ('true', 'false')),
                      ('autoenter', ('true', 'false')),
                      # (more of its look: the date's style, what a typed character shows as, which name, each power button,
                      # coming in or there at once, the shade's colour)
                      ('datestyle', ('long', 'short', 'numbers')), ('dots', ('dots', 'stars', 'squares', 'none')), ('name', ('full', 'login')),
                      ('powersleep', ('true', 'false')), ('powerrestart', ('true', 'false')), ('poweroff', ('true', 'false')),
                      ('intro', ('true', 'false')), ('tint', ('theme', 'accent', 'black')), ('powerplace', ('right', 'center')),
                      # (what stands in the Dunes: the time in numbers, or the slab)
                      ('dunes', ('clock', 'monolith'))) + tuple((f'part{n}', ('true', 'false')) for n in PARTS):
    v = colors.get(name, '')
    if v in allowed:
        lines.append(f'{name}={v}')
# (the keyboard's layout, for the designs that show it: SDDM itself doesn't know it on Wayland)
v = colors.get('keymap', '')
if v and len(v) <= 24 and all(ch.isalnum() or ch in '_-,()' for ch in v):
    lines.append(f'keymap={quoted(v) if "," in v else v}')
# (the desktops Monolith is set up on, by their session file's name: "the same in all of them" is only said of those)
ours = [w for w in colors.get('ours', '').split() if len(w) <= 40 and all(ch.isalnum() or ch in '_.-' for ch in w)]
if ours:
    lines.append(f'ours={" ".join(ours)}')
v = colors.get('version', '')
if v and len(v) < 20 and all(ch.isalnum() or ch in '.-' for ch in v):
    lines.append(f'version={v}')
# (numbers: its size in percent, darker edges and grain 0..100, seconds left alone before it clears)
for name, lo, hi in (('size', 60, 140), ('vignette', 0, 100), ('grain', 0, 100), ('rest', 0, 3600)):
    v = colors.get(name, '')
    if v.isdigit() and lo <= int(v) <= hi:
        lines.append(f'{name}={v}')
# (a font of its own, by its name)
v = colors.get('ownfont', '').strip()
if v and len(v) <= 60 and all(ch.isalnum() or ch in ' _.-' for ch in v):
    lines.append(f'ownfont={quoted(v)}')
dim = colors.get('dim', '')
if dim.isdigit() and 0 <= int(dim) <= 100:
    lines.append(f'dim={dim}')
for name in ('primary', 'onPrimary', 'surface', 'onSurface', 'onSurfaceVariant', 'container', 'error', 'outline'):
    v = colors.get(name, '')
    if len(v) == 7 and v.startswith('#'):
        lines.append(f'{name}={v}')
# (who SDDM lets in without a password: its rules say so, this only tells the login screen)
nopass = [u for u in colors.get('nopass', '').split() if all(ch.isalnum() or ch in '_.-' for ch in u)]
if nopass:
    lines.append(f'nopass={" ".join(nopass)}')
# the screen's words in your language (shell's tr), and its language for the date (#53)
lang = colors.get('lang', '')
if lang and all(ch.isalnum() or ch == '-' for ch in lang):
    lines.append(f'locale={lang.replace("-", "_")}')
for name in ('t_wrong', 't_caps', 't_password', 't_sleep', 't_restart', 't_off', 't_enter', 't_learn', 't_again', 't_type', 'greeting',
             # (the six full designs' own words; %1 in t_where is your name, in t_start the desktop)
             't_switch', 't_last', 't_where', 't_same', 't_start', 't_start0', 't_lay_bedrock', 't_lay_niri', 't_lay_hyprland', 't_lay_sway',
             't_lay_mango', 't_lay_driftwm', 't_lay_umbriel', 't_lay_monolith', 't_lay_other', 't_board', 't_from', 't_login', 't_to',
             't_passenger', 't_date', 't_leaves', 't_keys', 't_passw', 't_seat', 't_oneway_night', 't_oneway_day', 't_thetime', 't_aslong',
             't_enterkey', 't_day', 't_desktop'):
    v = colors.get(name, '').replace('\n', ' ').strip()
    if v:
        lines.append(f'{name}={quoted(v)}')
text = '\n'.join(lines) + '\n'
try:
    old = open(f'{D}/theme.conf.user').read()
except OSError:
    old = ''
if text != old:
    tmp = f'{D}/.theme.conf.user.tmp'
    with open(tmp, 'w') as fh:
        fh.write(text)
    os.chmod(tmp, 0o644)
    os.replace(tmp, f'{D}/theme.conf.user')
