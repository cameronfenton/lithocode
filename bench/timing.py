import subprocess,time,statistics,sys,json
cmd=sys.argv[1:]
for args in [['--help'],['--status','--json'],['--mode','fast','--tools','none','--json','--max-tokens','32','-p','Reply with exactly OK']]:
    samples=[]
    for i in range(11):
        start=time.perf_counter()
        out=subprocess.check_output(cmd+args)
        elapsed=(time.perf_counter()-start)*1000
        if '-p' in args: assert json.loads(out)['answer'].strip()=='OK',out
        if i: samples.append(round(elapsed,2))
    print(args,statistics.median(samples),samples,flush=True)
