import ctypes, pathlib, re, subprocess, sys
from pathlib import Path
if sys.platform != 'win32':
    sys.exit(1)
root = Path('C:/Program Files/Microsoft Visual Studio')
tool = sorted(root.glob('*/*/VC/Tools/MSVC/*/bin/Hostx64/x64/dumpbin.exe'))[-1]
for exe in Path('src-tauri/target/debug/deps').glob('coplayer_lib-*.exe'):
    print(exe)
    dll = None
    for line in subprocess.check_output([tool, '/imports', exe], text=True, errors='replace').splitlines():
        name = line.strip()
        if name.lower().endswith('.dll'):
            print(name)
            try: dll = ctypes.WinDLL(name)
            except OSError as e:
                print(e)
                dll = None
        match = re.fullmatch(r'[0-9A-Fa-f]+\s+(\S+)',name)
        if dll and match:
            try: getattr(dll,match[1])
            except AttributeError: print('MISSING',dll._name,match[1])
sys.exit(1)
