import os, subprocess, time, sys, signal, wave, array
from pathlib import Path

assert not Path('/dev/snd').exists()
assert not Path('/run/user').exists()
os.mkdir('/tmp/runtime',0o700)
os.environ['XDG_RUNTIME_DIR'] = '/tmp/runtime'
os.environ['XDG_CONFIG_HOME'] = '/tmp/config'
os.environ['XDG_STATE_HOME'] = '/tmp/state'
os.environ['XDG_CACHE_HOME'] = '/tmp/cache'
os.environ['PIPEWIRE_RUNTIME_DIR'] = '/tmp/runtime'
os.environ['PIPEWIRE_LATENCY'] = '256/48000'
children = []
def server():
    children.append(subprocess.Popen(['pipewire']))
    time.sleep(.4)
    subprocess.run(['pw-cli','create-node','adapter','{ factory.name = support.null-audio-sink node.name = cadence-null node.description = "Cadence test" media.class = Audio/Sink audio.position = [ FL FR ] object.linger = true adapter.auto-port-config = { mode = dsp monitor = true position = preserve } }'],check=True,timeout=4)
    children.append(subprocess.Popen(['wireplumber']))
    time.sleep(1.)
try:
    server()
    if os.environ.get('MONITOR'):
        monitor = subprocess.Popen(['pw-record','-P','{ stream.capture.sink = true }','--target','cadence-null','--channels','2','--rate','48000','--format','s16','/tmp/monitor.wav'])
        children.append(monitor)
        time.sleep(.1)
    probe = subprocess.Popen(['/probe','pipewire'])
    children.append(probe)
    time.sleep(.5)
    subprocess.run(['pw-link','-l'],check=True,timeout=4)
    if os.environ.get('DISCONNECT'):
        time.sleep(1.)
        children[0].terminate()
        children[0].wait(timeout=2)
        if os.environ.get('RECONNECT'):
            server()
            Path('/tmp/reconnected').touch()
            time.sleep(.4)
            subprocess.run(['pw-link','-l'],check=True,timeout=4)
    rc=probe.wait(timeout=15)
    if os.environ.get('MONITOR'):
        monitor.send_signal(signal.SIGINT)
        monitor.wait(timeout=2)
        with wave.open('/tmp/monitor.wav','rb') as w:
            pcm=array.array('h',w.readframes(w.getnframes()))
            print('sink frames',w.getnframes(),'peak',max(map(abs,pcm)),'rms',round((sum(x*x for x in pcm)/len(pcm))**.5,2))
            assert w.getnframes()>4*48000 and max(map(abs,pcm))>2000
            left=pcm[::2]
            first=next(i for i,x in enumerate(left) if x)
            last=len(left)-next(i for i,x in enumerate(reversed(left)) if x)
            silent=sum(not any(left[i:i+240]) for i in range(first,last-240,240))
            print('zero blocks inside sink signal (5ms)',silent)
    sys.exit(rc)
finally:
    for c in reversed(children):
        if c.poll() is None:
            c.terminate()
            c.wait(timeout=2)
