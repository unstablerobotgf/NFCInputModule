# Send console lines to the board's serial console and print the replies. Port: NFC_PORT (default COM31).
import os, sys, time, serial
p = serial.Serial(os.environ.get('NFC_PORT', 'COM31'), 115200, timeout=0.1); p.dtr = True; time.sleep(0.3); p.read(4096)
p.write(('\r'.join(sys.argv[1:]) + '\r').encode())
buf = b''; t = time.time()
while time.time() - t < 1.5:
    d = p.read(4096)
    if d: buf += d; t = time.time()
print(buf.decode(errors='replace')); p.close()
