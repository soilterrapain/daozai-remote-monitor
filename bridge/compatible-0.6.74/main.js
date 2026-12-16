/* 岛仔远端监控。只读 schema 1 的本机快照。 */
const MINT = "#4ED3AC", AMBER = "#F4BF62", RED = "#FF7979";
const LABEL = {cpu:"CPU",gpu:"GPU",cpu_temp:"CPU 温度",temp:"GPU 温度",vram:"显存",ram:"内存"};
const CODE = {cpu:"C",gpu:"G",cpu_temp:"C°",temp:"G°",vram:"V",ram:"M"};
const PLACES = {cpu:"both",gpu:"both",temp:"both",cpu_temp:"off",ram:"page",vram:"page"};
const isTemp=k=>k==="cpu_temp"||k==="temp";
function selected(settings,where) {
    const list=where==="page"?["cpu","gpu","cpu_temp","temp","ram","vram"]:["cpu","gpu","temp","ram","vram","cpu_temp"];
    return list.filter(k=>{
        const place=settings["place_"+k]||PLACES[k];
        return place==="both"||place===where;
    });
}

function text(value,x,y,size,fill="$text",align="left",maxWidth=0) {
    const n = {text:value,at:[x,y],size,weight:600,fill};
    if (align !== "left") n.align = align;
    if (maxWidth) { n.max_width = maxWidth; n.lines = 1; }
    return n;
}
function box(x,y,w,h,r,fill) { return {rect:[x,y,w,h],r,fill}; }
function dot(x,y,r,fill) { return {circle:[x,y,r],fill}; }
function rule(x,y,w) { return box(x,y,w,1,0,"$track"); }
function clock(seconds,offset) {
    const t = Math.floor(seconds + offset*60);
    return [Math.floor(t/3600)%24,Math.floor(t/60)%60,t%60].map(v=>String(v).padStart(2,"0")).join(":");
}
function hint(title,lines,state="idle") {
    const nodes = [text(title,29,23,15),rule(29,34,329)];
    lines.forEach((line,i)=>{
        const y = 57 + 28*i;
        nodes.push(dot(39,y-4,9,"$track"),text(String(i+1),39,y,10,"$accent","center"),
            text(line,56,y,11.2,"$text","left",303));
    });
    return {status:{state,label:"远端监控"},pinned:null,canvas:{height:49+28*lines.length,nodes}};
}
function capacity(sample,prefix) {
    const used=sample[prefix+"_used"], total=sample[prefix+"_total"];
    if (!Number.isFinite(used) || used<0 || !Number.isFinite(total) || total<=0 || used>total) return null;
    return {used,total,free:total-used,pct:Math.round(100*used/total)};
}
function valid(n,max) { return Number.isFinite(n) && n>=0 && n<=max ? n : null; }
function loadSample(sample) {
    const s=sample||{};
    const caps={vram:capacity(s,"gpu_memory"),ram:capacity(s,"memory")};
    const value={cpu:valid(s.cpu_load,100),gpu:valid(s.gpu_load,100),cpu_temp:valid(s.cpu_temperature,150),temp:valid(s.gpu_temperature,250),
        ram:caps.ram?.pct??null,vram:caps.vram?.pct??null};
    return {caps,value};
}
function thresholds(settings) {
    return {usage:[+(settings.usage_warn||50),+(settings.usage_critical||80)],
        temp:[+(settings.temp_warn||75),+(settings.temp_critical||83)]};
}
function tone(k,n,limits) {
    if (n===null) return "$muted";
    const [warn,high]=isTemp(k)?limits.temp:limits.usage;
    return n>=high?RED:n>=warn?AMBER:MINT;
}
function issueText(h) {
    switch(h.issue) {
        case "ssh_config": return ["检查地址","填写 SSH 别名或 用户名@主机"];
        case "ssh_duplicate": return ["地址重复","保留一行，其他重复行可停用"];
        case "ssh_options": return ["检查选项","核对「SSH 高级设置」的地址和端口"];
        case "ssh_dns": return ["找不到主机","检查设备名，或将主机名换成 IP"];
        case "ssh_trust": return ["核对指纹","请先在终端核对远端主机指纹"];
        case "ssh_auth": return ["登录失败","检查用户名和 SSH 免密登录"];
        case "ssh_timeout": return ["连接超时","检查远端是否开机、网络是否连通"];
        case "ssh_refused": return ["连接被拒","检查远端 SSH 服务和端口"];
        case "ssh_data": return ["没有读数","检查远端 Windows 和 PowerShell"];
        case "local": return ["采集失败","请检查本机采集器"];
        default: return [h.local?"采集失败":"检查 SSH",h.local?"请检查本机采集器":"检查远端 SSH 服务、免密登录和指纹"];
    }
}
function describe(h,index,lag) {
    const age=Number.isSafeInteger(h.age) && h.age>=0 ? h.age : null;
    const expired=age!==null && age+Math.max(0,lag)>=120;
    const sample=age!==null && !expired && h.sample && typeof h.sample==="object" && !Array.isArray(h.sample) ? h.sample : null;
    const {caps,value}=loadSample(sample);
    const available=Object.values(value).some(n=>n!==null);
    const active=available && !h.failed;
    const waiting=!h.failed && age===null;
    let note, color;
    if (active) { note=h.local?"本机":"远端"; color=MINT; }
    else if (available) { note="上次读数"; color=AMBER; }
    else if (expired) { note="已过期"; color=RED; }
    else if (waiting) { note="采集中"; color="$muted"; }
    else { note=issueText(h)[0]; color=RED; }
    return {h,index,age,available,active,waiting,caps,value,note,color};
}
function sortRows(rows,order,keys) {
    const modes={
        issues:["异常优先",null,r=>r.active?2:r.waiting?1:0],
        free:["空闲显存 ↓","vram",r=>r.caps.vram?-r.caps.vram.free:null],
        load:["GPU ↑","gpu",r=>r.value.gpu],
        hot:["GPU 温度 ↓","temp",r=>r.value.temp===null?null:-r.value.temp],
        cpu_hot:["CPU 温度 ↓","cpu_temp",r=>r.value.cpu_temp===null?null:-r.value.cpu_temp]
    };
    const mode=modes[order];
    if (!Array.isArray(mode)) return "";
    const [label,key,rank]=mode;
    if (key && !keys.includes(key)) return "按列表";
    const score=r=>key && !r.active?Infinity:rank(r)??Infinity;
    rows.sort((a,b)=>score(a)-score(b)||a.index-b.index);
    return label;
}
function quantity(mib) {
    const gib=mib/1024;
    return gib>=100?String(Math.round(gib)):gib.toFixed(1).replace(/\.0$/,"");
}
function capText(c,free) {
    return c ? quantity(free?c.free:c.used)+" / "+quantity(c.total)+" GiB" : "—";
}
function percentShown(r,k,free) {
    const n=r.value[k];
    return free && r.caps[k] ? Math.round(100*r.caps[k].free/r.caps[k].total) : n;
}
// Preserve the distinguishing end of names such as GPU-WORKSTATION-02.
function shortName(name,space) {
    const chars=Array.from(name);
    const width=s=>s.reduce((w,c)=>w+(/[^ -~]/.test(c)?12:/[WM]/.test(c)?11:8),0);
    if (width(chars)<=space) return name;
    const end=chars.slice(-3);
    while (end.length>1 && width(end)+25>space) end.shift();
    const head=[];
    for (const c of chars) {
        if (width(head)+width(end)+width([c])+13>space) break;
        head.push(c);
    }
    return head.join("")+"…"+end.join("").replace(/^[-_]/,"");
}
function rail(nodes,x,y,w,n,color) {
    if (n===null) return;
    nodes.push(box(x,y,w,3,1.5,"$track"));
    if (n>0) nodes.push(box(x,y,Math.max(3,w*n/100),3,1.5,color));
}
function header(rows,stamp,order,page) {
    const online=rows.filter(r=>r.active).length;
    const issues=rows.filter(r=>!r.active && !r.waiting).length;
    const n=[dot(33,15,3.5,online?MINT:issues?AMBER:"$muted"),
        text(online+" / "+rows.length+" 在线",44,19,12.5)];
    if (issues) n.push(text(issues+" 台异常",124,19,11,AMBER));
    else if (order) n.push(text(order,124,19,10.5,"$muted"));
    n.push(text(stamp,275,19,10.5,"$muted","right"));
    navButton(n,287,3,"连接帮助","help-"+page,73);
    return n;
}
function columnPlan(keys,classic) {
    const caps=keys.filter(k=>k==="vram"||k==="ram");
    const separate=caps.length>0 && (keys.length>4 || (caps.length===2 && keys.length>3));
    const main=separate?keys.filter(k=>!caps.includes(k)):keys;
    const start=main.length===4?114:127, width=357-start;
    const weight=k=>caps.includes(k)?1.85:1;
    const unit=width/main.reduce((sum,k)=>sum+weight(k),0);
    let x=start;
    const columns=main.map(k=>{
        const w=unit*weight(k), cell={k,x:x+w/2,w,cap:caps.includes(k)};
        x+=w;
        return cell;
    });
    return {columns,extra:separate?caps:[],height:separate?77:classic?41:51,start};
}
function tableRow(nodes,r,y,plan,opts) {
    const {limits,free,classic}=opts;
    const top=y+(classic?16:20), bottom=y+(classic?31:37);
    if (r.h.failed && !r.available) {
        const [cause,tip]=issueText(r.h);
        const mid=y+plan.height/2;
        const title=text(shortName(r.h.name,98),43,mid-3,12,"$text","left",98);
        title.hover={hint:Array.from(r.h.name).slice(0,36).join("")};
        nodes.push(dot(33,mid-7,3,RED),title,text(r.note,43,mid+12,10,RED),
            text(r.note==="已过期"?cause:"自动重试中",151,mid-3,10.5,r.note==="已过期"?RED:"$muted"),
            text(tip,151,mid+12,10.2,"$muted","left",202),rule(30,y+plan.height-1,327));
        return;
    }
    const name=text(shortName(r.h.name,plan.start-46),43,top,12,"$text","left",plan.start-46);
    name.hover={hint:Array.from(r.h.name).slice(0,36).join("")};
    if(r.more) {
        const hit=box(28,y+2,plan.start-35,Math.min(plan.height-6,40),5,"#00000000");
        hit.hit={action:r.more};
        hit.hover={fill:"$track",hint:"查看各插槽和显卡，整机 GPU 取峰值、显存合计"};
        nodes.push(hit);
    }
    nodes.push(dot(33,top-4,3,r.color),name,
        Object.assign(text(r.note,43,bottom,10,r.more?"$accent":r.active?"$muted":r.color),
            r.available?{hover:{hint:r.h.failed?issueText(r.h)[1]:r.more?"点主机查看每个 CPU 和 GPU":"采样时间 "+opts.time(r.age)}}:{}));
    for (const {k,x,w,cap} of plan.columns) {
        const n=percentShown(r,k,free), c=r.active?tone(k,r.value[k],limits):"$muted";
        const value=n===null?"—":Math.round(n)+(isTemp(k)?"°":"%");
        const base=n===null?y+(classic?24:28):top;
        if (isTemp(k) && n!==null) {
            const mid=y+(classic?20:24);
            nodes.push(box(x-20,mid-10,40,20,6,r.active?tone(k,n,limits)+"1C":"$track"),
                text(value,x,mid+4,12.5,c,"center"));
        } else if (cap) {
            nodes.push(text(value,x,base,12.5,c,"center"));
            if(n!==null) nodes.push(text(capText(r.caps[k],free),x,bottom,9.4,"$muted","center",w-2));
        } else {
            const missing=k==="cpu_temp"&&n===null&&r.active;
            const reading=text(missing?"无读数":value,x,base,missing?10.5:13,n===null||!r.active?"$muted":c===MINT?"$text":c,"center");
            if(missing) reading.hover={hint:"请在这台电脑上检查 Core Temp 或硬件监控传感器"};
            nodes.push(reading);
            const width=Math.min(w-14,86);
            rail(nodes,x-width/2,bottom-6,width,n,c);
        }
    }
    plan.extra.forEach((k,i)=>{
        const x=31+i*170, n=percentShown(r,k,free), c=r.active?tone(k,r.value[k],limits):"$muted";
        nodes.push(text(LABEL[k]+(free?"剩余":"已用"),x,y+55,10,"$muted"),
            text(capText(r.caps[k],free),x+48,y+55,9.5,"$text","left",80),
            text(n===null?"—":n+"%",x+155,y+55,10.5,c,"right"));
        rail(nodes,x,y+62,155,n,c);
    });
    nodes.push(rule(30,y+plan.height-1,327));
}
// Additional socket / card lines belong to the same host, never to separate island slots.
function deviceRows(row,keys,free) {
    if (!row.available) return [];
    const result=[];
    const sample=row.h.sample;
    for (const [kind,devices,metrics] of [["CPU",sample.cpus,["cpu","cpu_temp"]],["GPU",sample.gpus,["gpu","temp","vram"]]]) {
        const list=metrics.filter(k=>keys.includes(k));
        if (!list.length||!Array.isArray(devices)||devices.length<2) continue;
        const seen=new Set();
        for(const d of devices.slice(0,64)) {
            if(!Number.isSafeInteger(d?.index)||d.index<0||seen.has(d.index)) continue;
            seen.add(d.index);
            const values=loadSample(d);
            const items=list.map(k=>{
                const v=values.value[k];
                const value=k==="vram"?capText(values.caps.vram,free):v===null?"—":Math.round(v)+(isTemp(k)?"°":"%");
                return (k==="vram"?(free?"剩余 ":"显存 "):isTemp(k)?"温度 ":"占用 ")+value;
            });
            result.push([kind+" "+d.index,items.join("    ")]);
        }
    }
    return result;
}
function navButton(nodes,x,y,label,id,width=76) {
    const button=box(x,y,width,23,7,"$card");
    if(id) {
        button.hit={action:id};
        button.hover={fill:"$track",hint:label};
    }
    nodes.push(button,text(label,x+width/2,y+15.5,11,id?"$accent":"$muted","center"));
}
function pager(nodes,y,page,count,id,choose=false) {
    navButton(nodes,26,y,"上一页",page>0?id(page-1):null);
    if(choose) navButton(nodes,137,y,(page+1)+" / "+count+" · 选设备","pages-"+page,112);
    else nodes.push(text((page+1)+" / "+count,193,y+15.5,11.5,"$text","center"));
    navButton(nodes,284,y,"下一页",page+1<count?id(page+1):null);
}
function pagePicker(rows,page) {
    const nodes=[text("选择设备",29,21,15),text("点设备跳到所在页",357,21,10.5,"$muted","right")];
    navButton(nodes,26,31,"返回首页","home-"+page,76);
    nodes.push(text("当前第 "+(page+1)+" 页",357,47,10.5,"$muted","right"));
    rows.forEach((r,i)=>{
        const p=Math.floor(i/3), x=27+(i%2)*167, y=60+Math.floor(i/2)*24;
        const cell=box(x,y,162,21,6,p===page?"$track":"$card");
        cell.hit={action:"home-"+p};
        cell.hover={fill:"$track",hint:Array.from(r.h.name).slice(0,36).join("")+" · 第 "+(p+1)+" 页"};
        nodes.push(cell,dot(x+7,y+10,2.5,r.color),
            text(shortName(r.h.name,113),x+14,y+14,10.5,"$text","left",113),
            text(String(p+1),x+155,y+14,10,"$muted","right"));
    });
    return {height:64+Math.ceil(rows.length/2)*24,nodes};
}
function clamped(n,total) {
    return Number.isSafeInteger(n)?Math.max(0,Math.min(total-1,n)):0;
}
function deviceTable(r,lines,page,requested) {
    const count=Math.ceil(lines.length/6), part=clamped(requested,count);
    const nodes=[];
    navButton(nodes,25,4,"返回首页","home-"+page,76);
    nodes.push(text(shortName(r.h.name,184),116,20,13,"$text","left",184),
        text("设备明细",357,20,10.5,"$muted","right"));
    const size=Math.min(6,lines.length);
    lines.slice(part*6,part*6+6).forEach(([label,info],i)=>{
        const y=37+32*i;
        nodes.push(text(label,32,y+18,11.5,"$accent"),text(info,96,y+18,11,"$text","left",260),rule(29,y+29,328));
    });
    const bottom=38+size*32;
    if(count>1) pager(nodes,bottom,part,count,p=>"unit-"+page+"-"+r.index+"-"+p);
    nodes.push(text("整机 GPU 占用、温度分别取最高值，显存为合计",29,bottom+(count>1?43:16),10,"$muted"));
    return {height:bottom+(count>1?53:26),nodes};
}
function table(rows,keys,time,settings,limits,stamp,view) {
    const classic=keys.join(",")==="cpu,gpu,temp,vram", free=settings.capacity==="free";
    const plan=columnPlan(keys,classic);
    const order=sortRows(rows,settings.order,keys);
    const pageCount=Math.ceil(rows.length/3), page=clamped(view.page,pageCount);
    const target=rows.find(r=>r.index===view.unit && r.active);
    if(target) {
        const lines=deviceRows(target,keys,free);
        if(lines.length) return deviceTable(target,lines,page,view.part);
    }
    if (view.help) return connectHelp(page);
    if (view.pages && pageCount>1) return pagePicker(rows,page);
    const visible=rows.slice(page*3,page*3+3);
    const nodes=header(rows,time(0),order,page);
    nodes.push(box(24,30,339,24,7,"$card"),text("主机",33,46,10.5,"$muted"));
    for (const {x,k,cap} of plan.columns) {
        const title=LABEL[k]+(cap?(free?" · 剩余":" · 已用"):"");
        nodes.push(text(title,x,46,10.5,"$muted","center"));
    }
    const body=[], binds={};
    const viewport=Math.min(rows.length,3)*plan.height;
    visible.forEach((r,i)=>{
        const y=56+i*plan.height;
        if (!r.h.failed || !r.available) {
            if(r.active && deviceRows(r,keys,free).length){
                r.more="unit-"+page+"-"+r.index+"-0";
                r.note="设备明细 ›";
            }
            tableRow(body,r,y,plan,{limits,free,classic,time});
            return;
        }
        // One stale host must never set the expiry for the entire island.
        const key="cache"+i;
        binds[key]={countdown:{target_at:stamp+120-r.age,format:"HH:mm:ss"}};
        const old=[];
        tableRow(old,r,y,plan,{limits,free,classic,time});
        body.push({group:old,opacity:{bind:key,map:[0,1]}});
        const ended=[dot(33,y+15,3,RED),
            text(shortName(r.h.name,90),43,y+19,12,"$text","left",90),
            text("已过期",144,y+19,11,RED),
            text(issueText(r.h)[0]+" · 自动重试",349,y+19,10.5,"$muted","right"),rule(30,y+plan.height-1,327)];
        body.push({group:ended,opacity:{bind:key,map:[1,0]}});
    });
    const height=viewport+(pageCount>1?89:60);
    if(pageCount>1) pager(nodes,60+viewport,page,pageCount,p=>"home-"+p,true);
    nodes.push({id:"hosts",group:body,clip:[24,56,339,viewport]});
    return Object.keys(binds).length?{height,nodes,binds}:{height,nodes};
}
// The host rotates multiple pinned canvases. Keep one to three readings per frame.
function rings(slots,metrics,settings) {
    const nodes=[], width=slots.length===1?150:slots.length===2?76:52;
    const colors={cpu:"#63DACF",gpu:"#AB9CF5",ram:"#E9BD75",vram:"#84BFFF",cpu_temp:"#F09875",temp:"#EF8BAC"};
    const names=slots.map(r=>Array.from(r.h.name).slice(0,6).join(""));
    slots.forEach((row,index)=>{
        const x=index*width, single=slots.length===1;
        const name=names.indexOf(names[index])!==names.lastIndexOf(names[index])?
            "#"+(row.index+1):names[index];
        nodes.push(text(name,single?x:x+width/2,single?14:7,single?8:7,"$text",single?"left":"center",single?31:width-3));
        metrics.forEach((key,j)=>{
            const cx=single?x+41+j*39:x+(j+.5)*width/metrics.length, cy=single?11:14.8;
            const n=percentShown(row,key,settings.capacity==="free"), radius=single?8:6;
            const arc=(sweep,stroke)=>({arc:{c:[cx,cy],r:radius,start:-90,sweep},stroke,width:single?2:1.4,cap:"round"});
            nodes.push(arc(360,"$track"));
            if(n>0) nodes.push(arc(3.6*Math.min(n,100),colors[key]));
            const label=n===null?"–":String(Math.round(n))+(isTemp(key)?"°":"");
            if(single) {
                nodes.push(text(CODE[key],cx,cy+2.5,7,colors[key],"center"),
                    text(label+(n===null||isTemp(key)?"":"%"),cx+11,cy+3,8,"$text"));
            } else {
                const value=text(label,cx,cy+2.1,6,"$text","center");
                nodes.push(value);
            }
        });
    });
    return {canvas:{width:slots.length*width,nodes}};
}
function pinned(rows,keys,settings,limits) {
    const slots=rows.filter(r=>r.active && !r.h.detail).slice(0,3);
    if (!slots.length || !keys.length) return null;
    const frames=[];
    for(let i=0;i<keys.length;i+=3) {
        const group=keys.slice(i,i+3);
        const frame=settings.bar_style==="rings"?rings(slots,group,settings):digits(slots,group,settings,limits,keys);
        frames.push(frame.canvas);
    }
    return {canvas:frames.length===1?frames[0]:frames};
}
function digits(slots,group,settings,limits,all) {
    const classic=group.join(",")==="cpu,gpu,temp";
    const pinKeys=group.includes("temp")?["temp",...group.filter(k=>k!=="temp")]:group;
    const nodes=[], width=classic?52:Math.min(76,Math.floor(156/slots.length));
    const nameWidth=width-24;
    const names=slots.map(r=>Array.from(r.h.name));
    const length=Math.min(6,Math.floor((nameWidth-1)/7.9));
    const prefix=names.map(n=>n.slice(0,length).join(""));
    const namesShown=prefix.map((part,i)=>{
        if (prefix.indexOf(part)===prefix.lastIndexOf(part)) return part;
        return names[i].slice(-length).join("").replace(/^[-_]/,"")||part;
    });
    slots.forEach((r,i)=>{
        const x=i*width;
        const part=namesShown[i];
        const name=namesShown.indexOf(part)===namesShown.lastIndexOf(part)?part:"#"+(r.index+1);
        nodes.push(text(name,x,9,7.7,"$text","left",nameWidth-1));
        pinKeys.forEach((k,j)=>{
            const n=percentShown(r,k,settings.capacity==="free"), c=tone(k,r.value[k],limits);
            const s=n===null?"--":String(Math.round(n));
            const label=isTemp(k)?(k==="cpu_temp"?"C":all.includes("cpu_temp")?"G":"")+s+"°":CODE[k]+s;
            const first=j===0, w=first?width-nameWidth:width/(pinKeys.length-1);
            const xx=x+(first?nameWidth:(j-1)*(classic?17:w));
            nodes.push(text(label,xx,first?9:19,label.length>3&&w<20?6.4:7.3,c,"left",classic&&!first?17:w));
        });
    });
    return {canvas:{width:width*slots.length,nodes}};
}
function startHere() {
    const button=box(29,134,329,27,7,"$accent");
    button.hit={copy:"%APPDATA%\\Daozai\\compute-plugin-status.json"};
    button.hover={hint:"粘贴到「文件名」后点「打开」",opacity:0.88};
    const nodes=[
        text("连接远端电脑",29,22,15),text("先授权，再填 SSH 地址",357,21,10.5,"$muted","right"),
        text("在这台电脑上运行配套包里的 install.cmd。",29,44,11.5),
        rule(29,57,329),
        text("1",31,78,11,"$accent"),text("设置 → 插件 → 已安装 → 远端监控 → 授权数据源",50,78,11.3),
        text("2",31,100,11,"$accent"),text("点「选择并授权读取文件…」",50,100,11.5),
        text("选 compute-plugin-status.json，点「打开」",50,119,11.5),
        button,text("复制监控文件路径",193,152,11.5,"#102F32","center"),
        text("文件名没填好？复制后粘贴到「文件名」即可。",193,179,10.5,"$muted","center")
    ];
    return {status:{state:"idle",label:"远端监控"},pinned:null,canvas:{height:190,nodes}};
}
function connectHelp(page) {
    const first=page===undefined;
    const nodes=[text(first?"添加第一台远端电脑":"添加远端电脑",29,22,15)];
    if(first) nodes.push(text("已授权",357,21,11,MINT,"right"));
    else navButton(nodes,282,4,"返回首页","home-"+page);
    nodes.push(
        text("设置 → 远端监控 → 监控主机 → 添加一行",29,49,11.7),
        box(29,61,329,55,7,"$card"),
        text("SSH 地址",42,83,11,"$muted"),text("alex@lab-pc",130,83,12),
        text("示例",346,83,10,"$muted","right"),
        text("显示名称",42,104,11,"$muted"),text("自动编号",130,104,11.5),text("可改名",346,104,10,"$muted","right"),
        text("把「未填写」换成远端 Windows 用户名@电脑名或 IP。",29,136,11.1),
        text("也可以直接填 SSH 别名，或粘贴 ssh alex@lab-pc。",29,155,11),
        text("Tailscale 示例    alex@100.101.102.103",29,174,10.8,"$muted"),
        rule(29,186,329),
        text("确认能免密登录，点底部「保存设置」。",29,207,11.6,"$accent")
    );
    return {height:220,nodes};
}
function noHosts(settings) {
    let list;
    try { list=JSON.parse(settings.hosts||"[]"); } catch (_) { list=null; }
    if (!Array.isArray(list)) return hint("主机列表有误",["请在「远端监控」中检查并保存主机设置"]);
    if (!list.length) return {status:{state:"idle",label:"远端监控"},pinned:null,canvas:connectHelp()};
    if (list.every(h=>h?.enabled==="false")) return hint("主机均已停用",[
        "在「监控主机」中找到要恢复的设备",
        "选「首页与常驻」或「仅首页」，点「保存设置」"]);
    return hint("等待采集器",["已保存主机，岛仔每 60 秒更新一次",
        "仍无读数时，从桌面「岛仔（远端监控）」启动"]);
}
function action(input) {
    const id=input.action?.id||"";
    const main=/^home-(\d+)$/.exec(id);
    const detail=/^unit-(\d+)-(\d+)-(\d+)$/.exec(id);
    const pages=/^pages-(\d+)$/.exec(id);
    const help=/^help-(\d+)$/.exec(id);
    const view=pages?{pages:true,page:+pages[1]}:help?{help:true,page:+help[1]}:detail?{page:+detail[1],unit:+detail[2],part:+detail[3]}:{page:main?+main[1]:0};
    const out=refresh({...input,storage:{page:view.page},view});
    // Persist only a page number. Device drilldown is transient to avoid reusing a host after edits.
    return {...out,storage:{page:view.page}};
}
function refresh({source,now,settings={},tz,storage,view}) {
    if (!source || source.status==="unconfigured") return startHere();
    if (source.status!=="ready") return hint("无法读取快照",["检查文件路径和读取授权"],"offline");
    let data;
    try { data=JSON.parse(source.text); }
    catch (_) { return hint("快照格式错误",["请重新选择采集器状态文件"],"offline"); }
    if (data?.invalid) return hint("请检查主机设置",["主机名称不能留空或重复","检查地址、密钥别名和端口"]);
    if (!data || typeof data!=="object" || Array.isArray(data)) return hint("快照无效",["请检查采集器"],"offline");
    if (!Object.keys(data).length || data.updated_at===0) return noHosts(settings);
    const lag=now/1000-data.updated_at;
    if (!Number.isSafeInteger(data.updated_at)||!Number.isFinite(lag)||lag< -5||lag>=90)
        return hint("快照已过期",["请检查采集器和系统时间"],"offline");
    if (data.schema!==1) return hint("请检查采集器版本",["请使用同一安装包里的采集器"]);
    if (!Array.isArray(data.hosts)) return hint("主机数据无效",["检查状态文件"],"offline");
    if (!data.hosts.length) return noHosts(settings);
    const keys=selected(settings,"page"), barKeys=selected(settings,"bar"), limits=thresholds(settings);
    if (Object.values(limits).some(([lo,hi])=>!(lo<hi))) return hint("请检查预警阈值",["变黄阈值需要低于变红阈值"]);
    const hosts=data.hosts.slice(0,20);
    if (hosts.some(h=>!h||typeof h.name!=="string"||!h.name.trim()))
        return hint("主机数据无效",["检查状态文件"],"offline");
    const rows=hosts.map((h,i)=>describe(h,i,lag));
    const time=age=>clock(data.updated_at-age,tz?.offset_minutes??0);
    const state=rows.some(r=>!r.active&&!r.waiting)?"paused":rows.some(r=>r.active)?"running":"idle";
    const expires=rows.reduce((t,r)=>r.active?Math.min(t,data.updated_at+120-r.age):t,data.updated_at+90);
    // 常驻顺序只按设置列表，详情排序独立。
    const pin=pinned(rows,barKeys,settings,limits);
    const canvas=keys.length ? table(rows,keys,time,settings,limits,data.updated_at,view||{page:storage?.page})
        : hint("首页未选指标",["在「远端监控」设置中选择要看的指标",
            "选「仅首页」或「两处都看」，点「保存设置」"]).canvas;
    return {status:{state,label:"远端监控",observed_at:data.updated_at,expires_at:expires},canvas,pinned:pin};
}
