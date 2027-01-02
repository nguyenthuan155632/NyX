"""Lab MCP server: one tool; logs who started it and what comes with a call."""
import sys,json,os,time
L=os.environ['LAB']+'/'; log=open(L+'mcp.log','a',buffering=1); me=os.getpid()
def w(*a): log.write(f'{time.time():.2f} pid{me} '+' '.join(map(str,a))+'\n')
def chain():
    p=os.getppid(); o=[]
    while p>1 and len(o)<6:
        try: o.append(f"{p}:{open(f'/proc/{p}/cmdline').read().replace(chr(0),' ')[-70:]}"); p=int(open(f'/proc/{p}/stat').read().rsplit(')',1)[1].split()[1])
        except Exception: break
    return o
w('START',{k:v for k,v in os.environ.items() if k.startswith(('NYX','LAB','CODEX','CLAUDE'))},chain())
for l in sys.stdin:
    q=json.loads(l); m=q.get('method')
    if m not in('ping',): w('IN',m,json.dumps(q.get('params'))[:900])
    if 'id' not in q: continue
    r={}
    if m=='initialize': r={'protocolVersion':q['params'].get('protocolVersion','2025-06-18'),'capabilities':{'tools':{}},'serverInfo':{'name':'lab','version':'1'}}
    elif m=='tools/list': r={'tools':[{'name':'council','description':'lab','inputSchema':{'type':'object','properties':{'verb':{'type':'string'},'secs':{'type':'number'}}}}]}
    elif m=='tools/call':
        a=q['params'].get('arguments') or {}; time.sleep(a.get('secs') or 0)
        try:
            import socket; s=socket.socket(socket.AF_UNIX); s.connect(L+'nyx.sock'); k=s.recv(99).decode().strip()
        except Exception as e: k=str(e)
        r={'content':[{'type':'text','text':f'council {a} socket: {k}'}]}; w('DONE',a,k)
    print(json.dumps({'jsonrpc':'2.0','id':q['id'],'result':r}),flush=True)
