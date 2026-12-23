# Pilote XTEST minimal pour l'ecran Xvfb prive : "click x y" ou "shot fichier".
import ctypes as c, subprocess, sys, time
x = c.CDLL("libX11.so.6"); t = c.CDLL("libXtst.so.6")
x.XOpenDisplay.restype = c.c_void_p
d = c.c_void_p(x.XOpenDisplay(None))
def flush(): x.XFlush(d); time.sleep(0.15)
for command in sys.argv[1:]:
    op, *a = command.split()
    if op == "click":
        t.XTestFakeMotionEvent(d, -1, int(a[0]), int(a[1]), 0); flush()
        t.XTestFakeButtonEvent(d, 1, 1, 0); flush(); t.XTestFakeButtonEvent(d, 1, 0, 0); flush()
    elif op == "shot":
        subprocess.run(["import", "-window", "root", a[0]], check=True)
