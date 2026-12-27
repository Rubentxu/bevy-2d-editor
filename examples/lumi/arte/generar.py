"""Atlas de referencia LUMI. Python 3.8 o superior, solo biblioteca estándar."""
import argparse, hashlib, json, struct, zlib
from pathlib import Path

def atlas(seed):
    colors = ['211d37','583149','9c4938','e37745','ffb85b','ffe9a8',
              '103849','105456','249988','64df9e','dcfc92','fffde6',
              '522c60','a44065','f57979','72e5e3']
    palette = [bytes.fromhex(c+'ff') for c in colors]
    px = bytearray(256*32*4)
    state = seed & 0xffffffff
    def noise(limit):
        nonlocal state
        state = (state*1664525 + 1013904223) & 0xffffffff
        return (state >> 8) % limit

    def rect(x,y,w,h,c):
        assert 0<=x<=32-w and 0<=y<=32-h
        for yy in range(y,y+h):
            i=(yy*256+cell*32+x)*4
            px[i:i+4*w]=palette[c]*w

    def box(x,y,w,h,c):
        rect(x+1,y,w-2,h,0)
        rect(x,y+1,w,h-2,0)
        rect(x+1,y+1,w-2,h-2,c)

    for cell in range(3):
        dy = [0,1,-2][cell]
        for x,y in [[(10,25),(18,25)],[(6,25),(21,25)],[(8,24),(20,21)]][cell]:
            box(x,y-3,6,6,2)
            box(x,y,8,5,3)
            rect(x+2,y+1,4,1,4)
        y = dy+3
        rect(14,y+3,2,4,0)
        box(12,y,6,5,9)
        rect(14,y+1,2,1,11)
        box(9,y+13,15,10,2)
        rect(11,y+15,11,5,3)
        box(14,y+16,6,5,7)
        rect(16,y+17,2,2,10)
        for x,offset in [(5,[0,1,-4][cell]),(22,[1,-1,-5][cell])]:
            box(x,y+15+offset,6,7,3)
            rect(x+1,y+16+offset,3,2,4)
        box(6,y+5,21,12,2)
        rect(8,y+5,17,1,0)
        rect(9,y+6,15,1,4)
        rect(8,y+7,17,7,3)
        box(10,y+8,16,7,6)
        for x in [14,21]:
            rect(x,y+10,2,3,15)
            rect(x,y+10,2,1,11)
        rect(7,y+10,2,4,4)
        rect(9,y+7,3,1,5)

    cell=3
    for i,w in enumerate([2,4,6,8,10,12,14,14,14,12,10,6]):
        rect(16-w//2,13+i,w,1,0)
        if w>2: rect(17-w//2,13+i,w-2,1,8 if i>8 else 9)
    rect(13,17,3,5,10)
    rect(13,17,2,2,11)
    rect(15,9,2,6,7)
    for i in range(4):
        rect(8+i*2,7+i,4,2,8)
        rect(19-i,6+i,5,2,9)
    for x,y in [(5,16),(24,10),(21,25)]:
        rect(x,y+1,3,1,10)
        rect(x+1,y,1,3,11)
    cell=4
    for x in (4,12,21):
        box(x,22,6,6,12)
        rect(x+1,26,3,1,14)
    for x in (5,22):
        box(x,7,5,11,13)
        rect(x+1,8,3,3,14)
    box(3,13,26,12,12)
    box(7,10,18,8,13)
    rect(9,11,14,2,14)
    box(5,15,22,8,0)
    for x in [9,19]:
        rect(x,17,4,3,14)
        rect(x+1,18,2,2,5)
    rect(12,16,2,2,0)
    rect(18,16,2,2,0)
    cell=5
    rect(0,0,32,32,1)
    for i in range(45):
        rect(noise(29),8+noise(22),2+noise(3),1+noise(2),[0,2,3][noise(3)])
    for x in range(0,32,2):
        h=6+noise(6)
        rect(x,0,2,h+2,0)
        rect(x,0,2,h,7)
        rect(x,0,2,h-3,8)
        rect(x,0,2,2+noise(2),9)
        if noise(2): rect(x,0,2,1,10)
    cell=6
    box(4,8,24,22,2)
    box(7,4,18,12,3)
    rect(6,10,20,18,3)
    box(9,8,14,21,7)
    rect(11,10,10,18,6)
    for x in [6,24]:
        for y in [12,18,24]:
            rect(x,y,2,4,4)
    box(13,2,6,7,4)
    rect(15,4,2,3,10)
    for x in (11,15,19): rect(x,15,2,3,9)
    box(2,27,28,4,2)
    rect(4,28,24,1,4)
    cell=7
    box(4,14,24,9,2)
    box(0,9,32,9,3)
    rect(2,10,28,2,5)
    rect(2,12,28,2,4)
    for x in range(3,30,6): rect(x,14,2,2,1)
    for x in (7,14,21): rect(x,19,4,2,9)
    return bytes(px)

def png(px):
    def chunk(tag, data):
        return struct.pack('>I',len(data))+tag+data+struct.pack('>I',zlib.crc32(tag+data))
    scan=b''.join(b'\0'+px[i:i+1024] for i in range(0,len(px),1024))
    return (b'\x89PNG\r\n\x1a\n'+chunk(b'IHDR',struct.pack('>IIBBBBB',256,32,8,6,0,0,0))
            +chunk(b'IDAT',zlib.compress(scan,9))+chunk(b'IEND',b''))

if __name__=='__main__':
    cli=argparse.ArgumentParser(description=__doc__)
    cli.add_argument('--seed',type=int,default=4201)
    cli.add_argument('--out',type=Path,default=Path('.'))
    args=cli.parse_args()
    args.out.mkdir(exist_ok=True,parents=True)
    pixels=atlas(args.seed)
    data=png(pixels)
    meta=dict(version=1,seed=args.seed,celda=[32,32],columnas=8,filas=1,
              orden=['reposo','paso','salto','semilla','enemigo','tierra','puerta','plataforma'],
              sha256_rgba=hashlib.sha256(pixels).hexdigest(),sha256_png=hashlib.sha256(data).hexdigest())
    (args.out/'lumi.png').write_bytes(data)
    (args.out/'receta.json').write_text(json.dumps(meta,indent=2)+'\n',encoding='utf-8')
