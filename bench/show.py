"""Contact sheet of failing reftests (test | reference): show.py out.png test [test...]"""
import subprocess,sys,os,glob,shutil
from PIL import Image,ImageDraw
root=os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
out,tests=sys.argv[1],sys.argv[2:]
d=os.path.join(root,'bench/out/show');shutil.rmtree(d,ignore_errors=True);os.makedirs(d)
subprocess.run([root+'/target/fast/plume.exe','reftest',root+'/testdata/wpt',*tests,'--save',d],capture_output=True)
S=(400,300);sheet=Image.new('RGB',(S[0]*4+30,((len(tests)+1)//2)*(S[1]+16)),'#888');dr=ImageDraw.Draw(sheet)
for i,t in enumerate(tests):
    n=os.path.splitext(os.path.basename(t))[0]
    x,y=(i%2)*(S[0]*2+15),(i//2)*(S[1]+16);dr.text((x,y),n,fill='white')
    for k,f in enumerate([f'{d}/{n}.test.png',f'{d}/{n}.ref0.png']):
        if os.path.exists(f):
            im=Image.open(f).convert('RGB').crop((0,0,560,420)).resize(S)
            sheet.paste(im,(x+k*(S[0]+2),y+14))
sheet.save(out)
