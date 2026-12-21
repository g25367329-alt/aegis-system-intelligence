"""Generate original AEGIS shield / pulse application icon."""
from PIL import Image, ImageDraw
from pathlib import Path
out=Path(__file__).parent
im=Image.new("RGBA",(1024,1024))
d=ImageDraw.Draw(im)
d.rounded_rectangle((36,36,988,988),radius=232,fill="#0b1725",outline="#274755",width=24)
shield=[(512,162),(810,271),(810,511),(771,663),(666,787),(512,875),(358,787),(253,663),(214,511),(214,271)]
d.polygon(shield,fill="#142e3c")
d.line(shield+[shield[0]],fill="#54e9bf",width=36,joint="curve")
d.line([(286,512),(412,512),(466,386),(544,650),(602,512),(738,512)],fill="#c9fff0",width=38,joint="curve")
im.resize((256,256),Image.Resampling.LANCZOS).save(out/"aegis.ico",sizes=[(16,16),(24,24),(32,32),(48,48),(64,64),(128,128),(256,256)])
(out/"icon.rgba").write_bytes(im.resize((64,64),Image.Resampling.LANCZOS).tobytes())
