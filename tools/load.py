"""Keeps the graphics card fully busy like a game does: 60 frames a second, each about 14 ms of work. Seconds as argument."""
import sys, time, torch
a = torch.randn(4096, 4096, device="cuda"); end = time.time() + float(sys.argv[1])
torch.mm(a, a); torch.cuda.synchronize(); t = time.time(); [torch.mm(a, a) for _ in range(10)]; torch.cuda.synchronize(); one = (time.time() - t) / 10
n = max(1, int(0.014 / one)); print(f"{n} products of {one * 1e3:.1f} ms per frame")
while time.time() < end:
    s = time.time(); [torch.mm(a, a) for _ in range(n)]; torch.cuda.synchronize(); time.sleep(max(0, 1 / 60 - (time.time() - s)))
