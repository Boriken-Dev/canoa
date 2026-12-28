"""Checks an app that lives in the tray, on Linux, and one with a key that works in every program and a quick window: the test app (`app/`, built with `flutter build linux`) in a headless sway with swaybar, in
namespaces and on a session bus of its own, clicked by a virtual pointer (`linux_native/input.c`). The person's displays, bus and pointer are
never touched. The menu, which swaybar does not draw, is asked for over the bus as a panel asks for it.

    python3 -I tool/desktop_test/tray_linux.py --work DIR [--bundle DIR] [--apps wayland,x11] [--only life|term|tray|bus|one|anywhere] [--runs N] [--quota N]

Needs sway, swaybar, Xwayland, grim, gdbus, dbus-run-session, unshare, wayland-scanner and cc with the headers of wayland-client and xkbcommon.
--tests FLUTTER is the `flutter` that runs `test/anywhere_keys_x11_test.dart` on an X server of its own, in the part `anywhere` of x11; `flutter pub get` first.
--quota is a slow computer: all of it, the compositor too, gets N percent of one processor (systemd-run and the person's own systemd), where
a load beside it would hold up whatever else runs there. Prints a line a check, then `DONE passed P failed F`; the logs stay in --work.
"""
import argparse, glob, json, os, re, shutil, signal, subprocess, sys, time

HERE = os.path.dirname(os.path.abspath(__file__))
TITLE, LIFE = 'caney tray main', 'caney life main'
ITEM = 'org.kde.StatusNotifierItem'

parser = argparse.ArgumentParser()
parser.add_argument('--work', required=True)
parser.add_argument('--bundle', default=HERE + '/app/build/linux/arm64/release/bundle')
parser.add_argument('--apps', default='wayland,x11')
parser.add_argument('--only', default='')
parser.add_argument('--runs', type=int, default=1)
parser.add_argument('--quota', type=int, default=0)
parser.add_argument('--tests', default='')
parser.add_argument('--inside', action='store_true')
options = parser.parse_args()
work = os.path.abspath(options.work)
app_path = os.path.abspath(options.bundle) + '/caney_desktop_test'
bin_ = work + '/bin'
run = work + '/run'


def build():
    os.makedirs(bin_, exist_ok=True)
    native = HERE + '/linux_native'
    if os.path.exists(bin_ + '/caney-input') and os.path.getmtime(bin_ + '/caney-input') > os.path.getmtime(native + '/input.c'):
        return
    for kind, short in (('pointer', 'vp'), ('keyboard', 'vk')):
        for what, end in (('client-header', 'h'), ('private-code', 'c')):
            subprocess.run(['wayland-scanner', what, f'{native}/virtual-{kind}.xml', f'{bin_}/{short}.{end}'], check=True)
    subprocess.run(['cc', '-O1', '-I' + bin_, '-o', bin_ + '/caney-input', native + '/input.c', bin_ + '/vp.c', bin_ + '/vk.c',
                    '-lwayland-client', '-lxkbcommon'], check=True)


if not options.inside:
    if options.quota:
        # The same again, in a scope of its own; systemd-run finds the person's systemd by this folder, which the run itself does not see.
        there = {'XDG_RUNTIME_DIR': f'/run/user/{os.getuid()}'} | dict(os.environ)
        os.execvpe('systemd-run', ['systemd-run', '--user', '--scope', '--quiet', '-p', f'CPUQuota={options.quota}%', '--', sys.executable, '-I',
                                   os.path.abspath(__file__), *sys.argv[1:], '--quota', '0'], there)
    build()
    shutil.rmtree(run, ignore_errors=True)
    os.makedirs(run + '/xdg', mode=0o700)
    environment = {k: v for k, v in os.environ.items() if k not in ('DISPLAY', 'WAYLAND_DISPLAY', 'SWAYSOCK', 'WAYLAND_SOCKET',
                                                                  'DBUS_SESSION_BUS_ADDRESS')}
    environment |= {'XDG_RUNTIME_DIR': run + '/xdg', 'NO_AT_BRIDGE': '1', 'GTK_A11Y': 'none', 'GSETTINGS_BACKEND': 'memory'}
    again = [sys.executable, '-I', os.path.abspath(__file__), *sys.argv[1:], '--inside']
    # A /tmp of its own for Xwayland's sockets, and a network of its own for its abstract ones.
    sys.exit(subprocess.run(['unshare', '-r', '-m', '-n', '--propagation', 'private', '--', 'sh', '-c',
                             'ip link set lo up; mount -t tmpfs -o mode=1777 tmpfs /tmp && mkdir -m 1777 /tmp/.X11-unix && exec "$@"', 'sh', 'dbus-run-session',
                             '--config-file=' + HERE + '/dbus_session.conf', '--', *again], env=environment).returncode)

counts = {True: 0, False: 0}
env = dict(os.environ)
processes = []


def check(name, held, more=''):
    counts[bool(held)] += 1
    print(('PASS ' if held else 'FAIL ') + name + ('' if held or not more else f'   [{more}]'), flush=True)


def until(held, seconds=15.0):
    end = time.time() + seconds
    while time.time() < end:
        value = held()
        if value:
            return value
        time.sleep(0.03)
    return held()


def start(command, name, more=None):
    process = subprocess.Popen(command, env=env | (more or {}), stdin=subprocess.PIPE, stdout=open(f'{run}/{name}.log', 'a'), stderr=subprocess.STDOUT)
    processes.append(process)
    return process


def end(process):
    if process.poll() is None:
        process.terminate()
    try:
        return process.wait(5)
    except subprocess.TimeoutExpired:
        process.kill()
        return process.wait()


def sway(*words):
    return subprocess.run(['swaymsg', '-r', *words], env=env, capture_output=True, text=True).stdout


def windows():
    found, left = {}, [json.loads(sway('-t', 'get_tree') or '{}')]
    while left:
        node = left.pop()
        if node.get('pid') and node.get('name'):
            found[node['name']] = node
        left += node.get('nodes', []) + node.get('floating_nodes', [])
    return found


def picture(name):
    path = f'{run}/{name}.ppm'
    subprocess.run(['grim', '-t', 'ppm', path], env=env, check=True)
    data = open(path, 'rb').read()
    width, height = (int(number) for number in re.match(rb'P6\s(\d+)\s(\d+)\s', data).groups())
    return width, height, data[-width * height * 3:]


def icon(red, green, blue, name='bar'):
    """The middle of the icon of that colour in the bar, which is at the bottom."""
    width, height, pixels = picture(name)
    spots = [(at % width, at // width) for at in range((height - 40) * width, height * width)
             if pixels[at * 3] == red and pixels[at * 3 + 1] == green and pixels[at * 3 + 2] == blue]
    if len(spots) < 40:
        return None
    return sum(x for x, _ in spots) // len(spots), sum(y for _, y in spots) // len(spots)


open(run + '/sway.conf', 'w').write(f'''xwayland force
output HEADLESS-1 resolution 1200x800 position 0 0 scale 1
default_border none
default_floating_border none
focus_on_window_activation focus
for_window [title="^caney"] floating enable
exec echo $DISPLAY > {run}/display
bar {{
  id try
  position bottom
  tray_output *
  status_command tail -f /dev/null
}}
''')
compositor = start(['sway', '-c', run + '/sway.conf'], 'sway', {'WLR_BACKENDS': 'headless', 'WLR_RENDERER': 'pixman', 'WLR_LIBINPUT_NO_DEVICES': '1'})
until(lambda: glob.glob(run + '/xdg/sway-ipc.*.sock') and os.path.exists(run + '/display') and os.path.getsize(run + '/display'), 15)
env['SWAYSOCK'] = glob.glob(run + '/xdg/sway-ipc.*.sock')[0]
env['WAYLAND_DISPLAY'] = 'wayland-1'
display = open(run + '/display').read().strip()
pointer = start([bin_ + '/caney-input'], 'input')
until(lambda: 'ready' in open(run + '/input.log').read())


def click(x, y):
    for words in (f'move {x} {y} 1200 800', 'press', 'release'):
        pointer.stdin.write((words + '\n').encode())
        pointer.stdin.flush()
        time.sleep(0.1)


def bus(*words):
    done = subprocess.run(['gdbus', 'call', '--session', *words], env=env, capture_output=True, text=True)
    if done.returncode:
        print('NOTE gdbus', words[-1], done.stderr.strip()[:300], flush=True)
        return None
    return done.stdout.strip()


def item_names():
    answer = bus('--dest', 'org.kde.StatusNotifierWatcher', '--object-path', '/StatusNotifierWatcher', '--method',
                 'org.freedesktop.DBus.Properties.Get', 'org.kde.StatusNotifierWatcher', 'RegisteredStatusNotifierItems')
    return re.findall(r"'(:[\d.]+)", answer or '')


def menu(name):
    """The labels of the menu and their numbers, as a panel reads them before it draws it."""
    path = ['--dest', name, '--object-path', '/MenuBar', '--method']
    bus(*path, 'com.canonical.dbusmenu.AboutToShow', 'int32 0')
    layout = bus(*path, 'com.canonical.dbusmenu.GetLayout', 'int32 0', 'int32 -1', '@as []') or ''
    return {label: int(number) for number, label in re.findall(r"\((\d+), \{[^{}]*'label': <'([^']*)'>", layout)}


def choose(name, number):
    return bus('--dest', name, '--object-path', '/MenuBar', '--method', 'com.canonical.dbusmenu.Event', f'int32 {number}', 'clicked', '<0>',
               'uint32 0')


own_bars = []


def bar_pids():
    """swaybar's processes below this sway or this check, and no other."""
    found = [bar.pid for bar in own_bars if bar.poll() is None]
    for pid in filter(str.isdigit, os.listdir('/proc')):
        try:
            if open(f'/proc/{pid}/comm').read().strip() != 'swaybar':
                continue
            at = int(pid)
            while at > 1 and at != compositor.pid:
                at = int(open(f'/proc/{at}/stat').read().rsplit(')', 1)[1].split()[1])
            if at == compositor.pid:
                found.append(int(pid))
        except OSError:
            pass
    return found


def kind(app):
    # Xwayland has no GBM here, and its GLX refuses Flutter's context: the engine's software renderer draws instead.
    # LIBGL_ALWAYS_SOFTWARE for both: WSL's graphics driver may hang as a process ends.
    return {'LIBGL_ALWAYS_SOFTWARE': '1'} | ({'GDK_BACKEND': 'x11', 'DISPLAY': display, 'FLUTTER_LINUX_RENDERER': 'software'} if app == 'x11'
                                             else {'GDK_BACKEND': 'wayland'})


def life(app):
    for how in ('window', 'none', 'early', 'refused'):
        background = how in ('none', 'early')
        folder = f'{run}/life-{app}-{how}-{time.time():.0f}'
        os.makedirs(folder)
        process = start([app_path], f'life-{app}', kind(app) | {'CANEY_DESKTOP_LIFE': folder, 'CANEY_DESKTOP_LIFE_START': how})
        said = folder + '/life.txt'
        early, end_ = False, time.time() + 60
        while process.poll() is None and time.time() < end_:
            if background and not (os.path.exists(said) and os.path.getsize(said)):
                early = early or LIFE in windows()
            time.sleep(0.03)
        if process.poll() is None:
            stacks = subprocess.run(['eu-stack', '-p', str(process.pid)], capture_output=True, text=True).stdout
            open(f'{run}/stacks-{app}-{background}-{process.pid}.txt', 'w').write(stacks)
        stuck = process.poll() is None and 'cleanupLLVM' in stacks
        code = end(process)
        for line in open(said).read().splitlines() if os.path.exists(said) else []:
            check(f'{app}, start {how}: ' + line.split(': ', 1)[1], line.startswith('ok'))
        if stuck:
            print(f'NOTE {app}: the app ended, and its process hung in the clean-up of Mesa\'s software drawing')
        else:
            check(f'{app}: it ended by itself with exit code 0', code == 0, code)
        if background:
            check(f'{app}: sway saw no window of it before it was shown', not early)


def term(app):
    folder = f'{run}/term-{app}-{time.time():.0f}'
    os.makedirs(folder)
    process = start([app_path], f'term-{app}', kind(app) | {'CANEY_DESKTOP_LIFE': folder, 'CANEY_DESKTOP_LIFE_START': 'window'})
    said = folder + '/life.txt'
    until(lambda: os.path.exists(said) and 'started' in open(said).read(), 30)
    since = time.time()
    process.terminate()
    until(lambda: process.poll() is not None, 15)
    code = process.poll()
    text = open(said).read() if os.path.exists(said) else ''
    hung = False
    if code is None:
        stacks = subprocess.run(['eu-stack', '-p', str(process.pid)], capture_output=True, text=True).stdout
        hung = 'cleanupLLVM' in stacks
        open(f'{run}/stacks-term-{app}-{process.pid}.txt', 'w').write(stacks)
        if hung:
            print(f'NOTE {app}: the app ended, and its process hung in the clean-up of Mesa\'s software drawing')
    check(f'{app}: SIGTERM begins the last work, and the app ends after it', 'last work was waited for, once' in text and (hung or code == 0),
          f'{code} after {time.time() - since:.1f} s')
    end(process)


def tray(app):
    folder = f'{run}/tray-{app}-{time.time():.0f}'
    os.makedirs(folder)
    log = folder + '/tray.txt'
    more = kind(app) | {'CANEY_DESKTOP_TRAY': folder}

    def lines():
        return open(log).read().splitlines() if os.path.exists(log) else []

    def said(want, times=1, seconds=15.0):
        return until(lambda: sum(1 for line in lines() if re.fullmatch(want, line)) >= times, seconds)

    process = start([app_path, '--background'], f'tray-{app}', more)
    check(f'{app}: the icon is shown', said('tray shown'), lines())
    check(f'{app}: and no window', TITLE not in windows())
    at = until(lambda: icon(255, 0, 0))
    check(f'{app}: swaybar draws it, in its colour', at)
    if at:
        click(*at)
        check(f'{app}: a click on it brings the window up, in front', said('icon clicked, in front: true'), lines()[-3:])
        check(f'{app}: with the focus, as sway says', (windows().get(TITLE) or {}).get('focused'))
    sway(f'[title="^{TITLE}$"] kill')
    check(f'{app}: closing the window hides it', said('window false') and until(lambda: TITLE not in windows()) and process.poll() is None)
    names = item_names()
    check(f'{app}: one icon is registered', len(names) == 1, names)
    name = names[0] if names else ''
    first = menu(name)
    check(f'{app}: the menu has its lines, those beside it too', list(first) == ['Open (0)', 'Count &amp; go', 'More', 'Hide', 'Off', 'Quit']
          or list(first) == ['Open (0)', 'Count & go', 'More', 'Hide', 'Off', 'Quit'], first)
    count = next((number for label, number in first.items() if label.startswith('Count')), 0)
    choose(name, count)
    check(f'{app}: a line of it does what it says', said('count 1'))
    check(f'{app}: the icon has its new colour', until(lambda: icon(0, 192, 0)))
    check(f'{app}: the menu is of now', 'Open (1)' in menu(name))
    choose(name, count)
    check(f'{app}: the menu that was open before still does what it says', said('count 2'))
    bars = bar_pids()
    for pid in bars:
        os.kill(pid, signal.SIGTERM)
    # Two seconds for a bar that starts again. The app looks by itself every ten, so this one is told by the bus.
    check(f'{app}: with no bar the tray is said to be gone, within 4 seconds', bars and said('tray noTray', 1, 4), lines()[-3:])
    check(f'{app}: and the window is there', until(lambda: TITLE in windows()))
    own_bars.append(start(['swaybar', '-b', 'try'], 'bar'))
    check(f'{app}: a new bar gets the icon', said('tray shown', 2) and until(lambda: icon(255, 0, 0)))
    sway(f'[title="^{TITLE}$"] kill')
    until(lambda: TITLE not in windows())
    second = start([app_path, 'open', 'a b'], f'tray-{app}', more)
    check(f'{app}: a second start is handed over', until(lambda: second.poll() is not None, 15) and second.returncode == 7, second.returncode)
    check(f'{app}: with its words', said(r'start open\|a b in .*, token: false'), lines()[-4:])
    check(f'{app}: the first shows its window', said('raised by a start, in front: (true|false)') and until(lambda: TITLE in windows()))
    # A launcher's token: sway gives one to whoever asks, and it is not looked at here whether it is a good one.
    third = start([app_path, 'open'], f'tray-{app}', more | {'XDG_ACTIVATION_TOKEN': 'none-such'})
    until(lambda: third.poll() is not None, 15)
    check(f'{app}: the token of a launcher is found though GTK took it', said(r'start open in .*, token: true'), lines()[-3:])
    choose(name, menu(name).get('Quit', 0))
    check(f'{app}: Quit does the last work and ends it with exit code 0',
          until(lambda: process.poll() is not None, 8) and process.returncode == 0 and 'last work done' in lines(), (process.returncode, lines()[-3:]))
    check(f'{app}: the icon is gone', until(lambda: icon(255, 0, 0) is None) and not item_names())


def bus_ends(app):
    """On a session bus of its own, with a bar of its own there, that ends: GLib sends the app a SIGTERM then, as at the end of a session."""
    folder = f'{run}/bus-{app}-{time.time():.0f}'
    os.makedirs(folder)
    log, address = folder + '/tray.txt', f'unix:path={folder}/bus'
    there = {'DBUS_SESSION_BUS_ADDRESS': address}
    daemon = start(['dbus-daemon', '--config-file=' + HERE + '/dbus_session.conf', '--nofork', '--address=' + address], 'bus')
    until(lambda: os.path.exists(folder + '/bus'))
    bar = start(['swaybar', '-b', 'try'], 'bus-bar', there)

    def lines():
        return open(log).read().splitlines() if os.path.exists(log) else []

    process = start([app_path, '--background'], f'bus-{app}', kind(app) | there | {'CANEY_DESKTOP_TRAY': folder})
    check(f'{app}: on another bus the icon is shown, and no window', until(lambda: 'tray shown' in lines(), 30) and TITLE not in windows(), lines())
    daemon.terminate()
    check(f'{app}: as that bus ends the app does its last work and ends with exit code 0',
          until(lambda: process.poll() is not None, 30) and process.poll() == 0 and 'last work done' in lines(), (process.poll(), lines()[-3:]))
    for each in (process, bar, daemon):
        end(each)


def times(folder):
    """What each start said and when, in order."""
    return sorted(f'{line} ({name[6:-4]})' for name in os.listdir(folder) if name.startswith('times-')
                  for line in open(f'{folder}/{name}').read().splitlines())


def one(app):
    for round_ in range(1, 6):
        folder = f'{run}/one-{app}-{round_}-{time.time():.0f}'
        os.makedirs(folder)
        log = folder + '/tray.txt'
        more = kind(app) | {'CANEY_DESKTOP_TRAY': folder, 'CANEY_DESKTOP_NO_TRAY': '1'}

        def lines(want):
            return [line for line in (open(log).read().splitlines() if os.path.exists(log) else []) if re.fullmatch(want, line)]

        def go(*words):
            return start([app_path, *words], f'one-{app}', more)

        starts = [go('--background', f'number{i}') for i in range(8)]
        until(lambda: sum(p.poll() is None for p in starts) <= 1, 60)
        left = [p for p in starts if p.poll() is None]
        check(f'{app} {round_}: of 8 starts at once one goes on and 7 are handed over',
              len(left) == 1 and sum(p.returncode == 7 for p in starts) == 7 and len(lines('first .*')) == 1 and len(lines('start .*')) == 7,
              [p.returncode for p in starts])
        if not (len(left) == 1 and sum(p.returncode == 7 for p in starts) == 7):
            print('\n'.join(times(folder)))
        go('quit', 'slow')
        # A busy computer takes long to start one, and the next would come before it.
        until(lambda: lines('last work'), 60)
        after = go('--background', 'after')
        check(f'{app} {round_}: a start while the first quits is the next first', until(lambda: len(lines('first .*')) == 2, 20) and lines('last work done'),
              ([p.poll() for p in left], after.poll(), {name: open(f'{folder}/{name}').read() for name in os.listdir(folder) if 'second' in name}, times(folder)[-12:]))
        until(lambda: len(lines('ready')) == 2, 15)
        after.kill()
        third = go('--background')
        check(f'{app} {round_}: after a kill the next start is first', until(lambda: len(lines('ready')) == 3, 20))
        third.send_signal(signal.SIGSTOP)
        late = go('late')
        # Half a minute from its own start, since one that only starts may be silent too.
        check(f'{app} {round_}: one that hangs is said to', until(lambda: late.poll() is not None, 50) and late.returncode == 8
              and open(f'{folder}/second-{late.pid}.txt').read() == 'hung\n')
        third.send_signal(signal.SIGCONT)
        last = go('quit')
        check(f'{app} {round_}: and answers again as it goes on', until(lambda: last.poll() is not None and third.poll() is not None, 20)
              and (last.returncode, third.returncode) == (7, 0), (last.returncode, third.returncode))


def anywhere(app):
    folder = f'{run}/anywhere-{app}-{time.time():.0f}'
    os.makedirs(folder)
    log = folder + '/anywhere.txt'
    main, quick = 'caney anywhere main', 'caney anywhere quick'
    more = kind(app) | {'CANEY_DESKTOP_ANYWHERE': folder, 'CANEY_DESKTOP_ANYWHERE_KEY': 'Ctrl+Alt+K'}
    if app == 'x11':
        # As in a session of X11: in one of Wayland caney asks the portal, whatever the app's windows are.
        more |= {'WAYLAND_DISPLAY': '', 'XDG_SESSION_TYPE': 'x11'}
    process = start([app_path], f'anywhere-{app}', more)

    def lines():
        return open(log).read().splitlines() if os.path.exists(log) else []

    def said(want, times=1, seconds=10.0):
        return until(lambda: sum(1 for line in lines() if re.fullmatch(want, line)) >= times, seconds)

    def tell(words):
        process.stdin.write((words + '\n').encode())
        process.stdin.flush()

    def keys(words):
        pointer.stdin.write((words + '\n').encode())
        pointer.stdin.flush()
        time.sleep(0.3)

    def there():
        return windows().get(quick)

    said('ready', 1, 40)
    until(lambda: (windows().get(main) or {}).get('focused'))
    check(f'{app}: no quick window before it is opened', not there())
    # Left Ctrl, left Alt and K.
    chord = '29 56 37'
    opened = 0
    if app == 'x11':
        check(f'{app}: the X server gives the keys', 'key on' in lines(), lines())
        second = f'{folder}-second'
        os.makedirs(second)
        other = start([app_path], 'anywhere-second', more | {'CANEY_DESKTOP_ANYWHERE': second})
        check(f'{app}: and to no second program', until(lambda: os.path.exists(second + '/anywhere.txt') and 'key taken' in open(second + '/anywhere.txt').read(), 40))
        end(other)
        sway(f'[title="^{main}$"] focus')
        until(lambda: (windows().get(main) or {}).get('focused'))
        for lock, name in ((0, 'no lock'), (2, 'Caps Lock'), (16, 'Num Lock'), (18, 'both locks')):
            keys(f'locks {lock}')
            for _ in range(2):
                before = lines().count('pressed')
                keys('hold ' + chord)
                # An X server repeats a held key after 0.6 seconds, 25 times a second.
                time.sleep(1.5)
                keys('drop ' + chord)
                until(lambda: lines().count('pressed') > before, 3)
                time.sleep(0.3)
                check(f'{app}, {name}: a press held for 1.5 seconds is heard once', lines().count('pressed') == before + 1, lines()[-6:])
                opened += 1
                state = f'quick {"true" if opened % 2 else "false"}'
                check(f'{app}, {name}: and {"opens" if opened % 2 else "closes"} the quick window', lines()[-1] == state or said(state, (opened + 1) // 2, 3), lines()[-4:])
        keys('locks 0')
    else:
        check(f'{app}: this desktop has no keys of that kind, and it is said', 'key notHere' in lines(), lines())
    for i in range(1, 4):
        tell('open')
        check(f'{app} {i}: opened with the keyboard', said('opened open', i), lines()[-3:])
        node = until(lambda: there() and there().get('focused') and there()) or {}
        rect = node.get('rect', {})
        check(f'{app} {i}: sway has it floating, 640 by 60, with the focus', node.get('type') == 'floating_con' and (rect.get('width'), rect.get('height')) == (640, 60),
              (node.get('type'), rect, node.get('focused')))
        width, height, pixels = picture('quick')
        x, y = rect.get('x', 0) + rect.get('width', 0) - 20, rect.get('y', 0) + 30
        check(f'{app} {i}: it is drawn', until(lambda: picture('quick')[2][(y * width + x) * 3:][:3] == b'\x00\x00\xff', 3))
        keys('keys 30')
        keys('keys 48')
        check(f'{app} {i}: what is typed goes into it, and it holds nothing of before', said('typed ab', i) and lines().count('typed a') == i, lines()[-4:])
        tell('size 640 300')
        check(f'{app} {i}: it grows', until(lambda: (there() or {}).get('rect', {}).get('height') == 300), (there() or {}).get('rect'))
        tell('size 640 60')
        until(lambda: (there() or {}).get('rect', {}).get('height') == 60)
        if i == 1:
            keys('keys 1')
            check(f'{app} {i}: Escape closes it', until(lambda: not there()) and lines()[-1] == 'quick false', lines()[-3:])
            check(f'{app} {i}: and the window before has the focus', until(lambda: (windows().get(main) or {}).get('focused')))
        elif i == 2:
            sway(f'[title="^{main}$"] focus')
            check(f'{app} {i}: it goes as it loses the keyboard', until(lambda: not there()) and lines()[-1] == 'quick false', lines()[-3:])
            tell('hide')
            check(f'{app} {i}: the main window is hidden', until(lambda: main not in windows()))
        else:
            keys('hold 48')
            time.sleep(1.5)
            keys('drop 48')
            check(f'{app} {i}: a key held in it repeats, as the chord above did', re.fullmatch('typed abb{4,}', lines()[-1]), lines()[-1])
            tell('close')
            check(f'{app} {i}: closed with no other window of the app there, which goes on', said('closed') and until(lambda: not there()) and process.poll() is None)
    tell('quit')
    check(f'{app}: it ends with exit code 0', until(lambda: process.poll() is not None, 10) and process.returncode == 0, process.poll())
    if app != 'x11':
        return
    # sway has every window of X11 in its middle, wherever the window asks to be. A server with no window manager does as it is told.
    server = start(['Xwayland', ':77', '-geometry', '1000x700', '-noreset'], 'xwayland-77')
    until(lambda: os.path.exists('/tmp/.X11-unix/X77'))
    folder = f'{run}/anywhere-alone-{time.time():.0f}'
    os.makedirs(folder)
    log = folder + '/anywhere.txt'
    process = start([app_path], 'anywhere-alone', more | {'CANEY_DESKTOP_ANYWHERE': folder, 'DISPLAY': ':77'})
    said('ready', 1, 40)
    check('x11, no window manager: the X server gives the keys', 'key on' in lines(), lines())
    for i in range(1, 4):
        tell('open')
        said('opened .*', i)
        for height in (60, 300, 60):
            tell(f'size 640 {height}')
            time.sleep(0.5)
            before = len(lines())
            tell('where')
            until(lambda: len(lines()) > before)
            at = [int(number) for number in re.findall(r'-?\d+', lines()[-1])]
            check(f'x11, no window manager {i}: in the middle, a fifth down, {height} high',
                  len(at) == 6 and abs(at[0] - (at[4] - 640) // 2) <= 1 and abs(at[1] - at[5] // 5) <= 1 and at[2:4] == [640, height], lines()[-1])
        tell('close')
        said('closed', i)
    tell('quit')
    until(lambda: process.poll() is not None, 10)
    if options.tests:
        root = os.path.dirname(os.path.dirname(HERE))
        done = subprocess.run([options.tests, '--no-version-check', 'test', '--no-pub', '--timeout', '60s', 'test/anywhere_keys_x11_test.dart'], cwd=root,
                              env=env | {'CANEY_X11_DISPLAY': ':77', 'WAYLAND_DISPLAY': '', 'DISPLAY': ''}, capture_output=True, text=True, timeout=240)
        check('x11, no window manager: test/anywhere_keys_x11_test.dart', done.returncode == 0 and 'All tests passed' in done.stdout, done.stdout[-4000:] + done.stderr[-1000:])
    end(server)


try:
    for app in options.apps.split(',') * options.runs:
        for name, part in (('life', life), ('term', term), ('tray', tray), ('bus', bus_ends), ('one', one), ('anywhere', anywhere)):
            if options.only in ('', name):
                part(app)
finally:
    for process in reversed(processes):
        end(process)
print(f'DONE passed {counts[True]} failed {counts[False]}')
sys.exit(1 if counts[False] else 0)
