#!/bin/bash
# sheet.sh OUT NAME... : puts screenshots next to each other, two per row
cd "$(dirname "$0")/out"; uv run -q --with pillow python - "$@" <<'P'
import sys; from PIL import Image
a=[Image.open(f'{x}.png').convert('RGB') for x in sys.argv[2:]]; w=max(i.width for i in a); h=max(i.height for i in a)
W=Image.new('RGB',(w*2,h*((len(a)+1)//2)))
for i,m in enumerate(a): W.paste(m,(w*(i%2),h*(i//2)))
W.save(sys.argv[1]+'.png')
P
