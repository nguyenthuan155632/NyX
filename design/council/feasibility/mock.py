"""A stand-in model for both clients, on 127.0.0.1 only. Does what the last text of the person says:
RUN: cmd -> one shell call; SLOW n -> answers after n s; else says 'ok'. Logs every request."""
import json,sys,time,re,threading
from http.server import BaseHTTPRequestHandler,ThreadingHTTPServer
YIELD=int(sys.argv[3]) if len(sys.argv)>3 else 30000
LOG=open(sys.argv[2],'a',buffering=1); T0=time.time(); N=[0]
def texts(x):
    if isinstance(x,str): return [x]
    if isinstance(x,list): return [t for i in x for t in texts(i)]
    if isinstance(x,dict): return texts(x.get('text') or x.get('content') or x.get('output') or '')
    return []
class H(BaseHTTPRequestHandler):
    protocol_version='HTTP/1.1'
    def log_message(s,*a): pass
    def j(s,o,c=200):
        b=json.dumps(o).encode(); s.send_response(c); s.send_header('content-type','application/json'); s.send_header('content-length',str(len(b))); s.end_headers(); s.wfile.write(b)
    def do_GET(s): s.j({'data':[],'models':[]})
    def do_HEAD(s): s.send_response(200); s.send_header('content-length','0'); s.end_headers()
    def sse(s,evs):
        s.send_response(200); s.send_header('content-type','text/event-stream'); s.send_header('connection','close'); s.end_headers()
        for e in evs: s.wfile.write(f"event: {e['type']}\ndata: {json.dumps(e)}\n\n".encode()); s.wfile.flush()
        s.close_connection=True
    def do_POST(s):
        raw=s.rfile.read(int(s.headers.get('content-length') or 0)); 
        try: q=json.loads(raw)
        except Exception: return s.j({})
        p=s.path.split('?')[0]
        if p.endswith('count_tokens'): return s.j({'input_tokens':10})
        if not(p.endswith('/responses') or p.endswith('/messages')): LOG.write(json.dumps({'t':round(time.time()-T0,2),'other':p})+'\n'); return s.j({})
        for mm in set(re.findall(rb'[^\s"`\\\\]*projects/[^\s"`\\\\]*memory[^\s"`\\\\]*',raw)): LOG.write(json.dumps({'mem':mm.decode(),'t':0})+'\n')
        N[0]+=1; n=N[0]; codex=p.endswith('/responses'); items=q.get('input') if codex else q['messages']
        tools=[t.get('name') or t.get('type') for t in q.get('tools') or []]
        last=items[-1] if items else {}
        if codex:
            tail=[]; 
            for it in reversed(items):
                if it.get('role')=='assistant' or it.get('type') in('function_call','custom_tool_call'): break
                tail.insert(0,it)
            done=any(str(i.get('type','')).endswith('_output') for i in tail); said=[(i.get('role') or i.get('type'),' '.join(texts(i))) for i in tail]
        else:
            tail=[]
            for it in reversed(items):
                if it.get('role')=='assistant': break
                tail.insert(0,it)
            done=any(isinstance(i.get('content'),list) and any(x.get('type')=='tool_result' for x in i['content']) for i in tail); said=[(i.get('role'),' | '.join(texts(i.get('content')))) for i in tail]
        LOG.write(json.dumps({'t':round(time.time()-T0,2),'n':n,'model':q.get('model'),'tools':tools if n<3 else len(tools),'tail':[(r,t[-1500:]) for r,t in said]})+'\n')
        txt='\n'.join(t for r,t in said if r=='user'); txt=re.sub(r'<(system-reminder|environment_context|user_instructions)>.*?</\1>','',txt,flags=re.S)
        if 'Write the title' in txt or not tools and not codex: txt=''
        sm=re.search(r'TOOL: (\w+) (\{.*\})',txt)
        m=re.search(r'SLOW (\d+)',txt) 
        if m and not done: time.sleep(int(m[1]))
        r=re.search(r'RUN: (.+)',txt); mc=re.search(r'MCP: (\d+)',txt); call=(r or mc or sm) and not done and bool(tools)
        if codex:
            base={'id':f'resp_{n}','object':'response','status':'in_progress','output':[]}
            if call and mc:
                flat=json.dumps(q.get('tools')); ns=next((t for t in q['tools'] if t.get('type')=='namespace' and 'lab' in t['name']),None); nm=next((t for t in tools if t and 'council' in t),None)
                it={'type':'function_call','id':f'fc_{n}','call_id':f'call_{n}','name':nm or 'council','arguments':json.dumps({'verb':'wait','secs':int(mc[1])}),'status':'completed'}
                it['namespace']=ns['name'] if ns else 'mcp__lab'
                if 0: LOG.write('NOTOOL '+flat[:3000]+'\n')
            elif call:
                name=next((t for t in ('exec_command','shell_command','shell') if t in tools),tools[0]); cmd=r[1].strip()
                a={'exec_command':{'cmd':cmd,'yield_time_ms':YIELD},'shell_command':{'command':cmd},'shell':{'command':['bash','-lc',cmd]}}.get(name,{'cmd':cmd})
                it={'type':'function_call','id':f'fc_{n}','call_id':f'call_{n}','name':name,'arguments':json.dumps(a),'status':'completed'}
            else: it={'type':'message','id':f'msg_{n}','role':'assistant','status':'completed','content':[{'type':'output_text','text':f'ok {n}','annotations':[]}]}
            s.sse([{'type':'response.created','response':base},{'type':'response.output_item.added','output_index':0,'item':it},{'type':'response.output_item.done','output_index':0,'item':it},{'type':'response.completed','response':{**base,'status':'completed','output':[it],'usage':{'input_tokens':10,'input_tokens_details':{'cached_tokens':0},'output_tokens':5,'output_tokens_details':{'reasoning_tokens':0},'total_tokens':15}}}])
        else:
            mt=next((t for t in tools if t and 'council' in t),None); bl={'type':'tool_use','id':f'toolu_{n}','name':sm[1] if sm else (mt or 'mcp__lab__council') if mc else 'Bash','input':{}} if call and ('Bash' in tools or mt) else {'type':'text','text':''}
            d={'type':'input_json_delta','partial_json':sm[2] if sm else json.dumps({'verb':'wait','secs':int(mc[1])} if mc else {'command':r[1].strip(),'description':'lab','timeout':600000})} if bl['type']=='tool_use' else {'type':'text_delta','text':f'ok {n}'}
            msg={'id':f'msg_{n}','type':'message','role':'assistant','model':q.get('model'),'content':[],'stop_reason':None,'stop_sequence':None,'usage':{'input_tokens':10,'output_tokens':1}}
            stop='tool_use' if bl['type']=='tool_use' else 'end_turn'
            if not q.get('stream'): return s.j({**msg,'content':[{'type':'text','text':f'ok {n}'}],'stop_reason':'end_turn'})
            s.sse([{'type':'message_start','message':msg},{'type':'content_block_start','index':0,'content_block':bl},{'type':'content_block_delta','index':0,'delta':d},{'type':'content_block_stop','index':0},{'type':'message_delta','delta':{'stop_reason':stop,'stop_sequence':None},'usage':{'output_tokens':5}},{'type':'message_stop'}])
ThreadingHTTPServer(('127.0.0.1',int(sys.argv[1])),H).serve_forever()
