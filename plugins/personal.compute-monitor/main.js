const presets = {
    all: ["cpu","gpu","temp","vram"],
    cpu: ["cpu","ram"],
    gpu: ["gpu","temp","vram"],
    ram: ["ram","vram"]
};
function metrics(settings) {
    if (["cpu","gpu","ram"].includes(settings.mode)) return presets[settings.mode];
    const keys = presets.all.filter(k => settings.mode !== "custom" || settings["show_"+k] !== "false");
    if (settings.collect_memory === "true") keys.push("ram");
    return keys;
}
function percent(used,total) {
    return Number.isFinite(used) && used >= 0 && Number.isFinite(total) && total > 0
        ? Math.min(100,Math.round(100*used/total)) : null;
}
function reading(key,s,settings) {
    const values = {
        cpu:["C",s.cpu_load], gpu:["G",s.gpu_load], temp:["T",s.gpu_temperature],
        vram:["V",percent(s.gpu_memory_used,s.gpu_memory_total)],
        ram:["M",percent(s.memory_used,s.memory_total)]
    };
    const [prefix,value] = values[key];
    const thermal = key === "temp";
    const ok = Number.isFinite(value) && value >= 0 && value <= (thermal ? 250 : 100);
    const warn = thermal ? +(settings.temp_warn || 75) : +(settings.usage_warn || 50);
    const high = thermal ? +(settings.temp_critical || 83) : +(settings.usage_critical || 80);
    const fill = !ok ? "#929AA7" : value >= high ? "#F46D6D" : value >= warn ? "#F2C34E" : "#51D88A";
    const short = prefix+(ok ? Math.round(value) : "--");
    let label = short+(thermal ? "°" : "%");
    if (ok && (key === "vram" || key === "ram")) {
        const field = key === "ram" ? "memory" : "gpu_memory";
        label += "  "+(s[field+"_used"]/1024).toFixed(1)+"/"+(s[field+"_total"]/1024).toFixed(1)+" GiB";
    }
    return {short,label,fill};
}
function text(value,x,y,size,fill,width) {
    return {text:value,at:[x,y],size,weight:600,fill,max_width:width,lines:1};
}
function notice(message,state="idle") {
    return {status:{state,label:"远端监控"},pinned:null,
        canvas:{height:80,nodes:[text(message,36,43,11,"$muted",315)]}};
}
function refresh({source,now,settings={}}) {
    if (!source || source.status === "unconfigured") return notice("启动采集器，在插件设置中授权 compute-plugin-status.json");
    if (source.status !== "ready") return notice("读不到状态文件，请检查文件路径和授权","offline");
    let data;
    try { data=JSON.parse(source.text); } catch (_) { return notice("文件格式错误，请重新选择采集器状态文件","offline"); }
    if (data?.invalid) return notice("检查主机名称是否重复、SSH 地址及端口是否有效");
    if (!data || typeof data!=="object" || Array.isArray(data)) return notice("快照格式无效","offline");
    if (Object.keys(data).length===0 || data.updated_at===0) return notice("等待采集器，请用监控快捷方式启动岛仔");
    if (!Number.isSafeInteger(data.updated_at)) return notice("快照时间无效","offline");
    const lag = now/1000-data.updated_at;
    if (!Number.isFinite(lag) || lag < -5 || lag >= 90) return notice("数据已过期，请检查采集器和系统时间","offline");
    if (data.schema !== 1 || !Array.isArray(data.hosts)) return notice("请升级至 1.1 版采集器");
    if (!data.hosts.length) return notice("在设置中添加主机，SSH 地址填“本机”可查看本机");
    const keys=metrics(settings);
    if (!keys.length) return notice("自定义模式至少需要打开一个指标");
    if (+(settings.usage_warn||50)>=+(settings.usage_critical||80) ||
        +(settings.temp_warn||75)>=+(settings.temp_critical||83)) return notice("黄色阈值应低于红色阈值");
    const rows=[], pinned=[];
    let count=0, online=0, failures=0;
    let expires=data.updated_at+90;
    const hosts=data.hosts.slice(0,20);
    const rowHeight=58;
    for (let i=0;i<hosts.length;i++) {
        const h=hosts[i];
        if (!h || typeof h.name!=="string" || !h.name.trim()) return notice("主机数据无效，请检查采集器","offline");
        const y=i*rowHeight+3;
        const hasAge=Number.isSafeInteger(h.age) && h.age>=0;
        const expired=hasAge && h.age+Math.max(0,lag)>=120;
        const fresh=hasAge && !expired && h.sample && typeof h.sample==="object" && !Array.isArray(h.sample);
        if (fresh) expires=Math.min(expires,data.updated_at+120-h.age);
        if (h.failed || expired) failures++;
        const active=fresh && !h.failed;
        if (active) online++;
        const color=active?"#72B7FF":fresh?"#F2C34E":h.failed||h.age!=null?"#F46D6D":"#929AA7";
        const note=active?"":fresh?"上次读数":expired?"已过期":h.failed?(h.local?"采集失败":"检查 SSH"):h.age!=null?"已过期":"采集中";
        rows.push({rect:[34,y,319,53],r:7,fill:"$card"});
        rows.push(text(h.name.slice(0,32),42,y+20,11,color,72));
        if (note) rows.push(text(note,42,y+40,10,color,72));
        const values=keys.map(k=>reading(k,fresh?h.sample:{},settings));
        const compact=keys.filter(k=>k!=="ram" && k!=="vram");
        const memory=keys.filter(k=>!compact.includes(k));
        for (const group of [compact,memory]) {
            const width=228/group.length;
            group.forEach((k,j)=>{
                const v=values[keys.indexOf(k)];
                const baseline=!compact.length||!memory.length?31:group===compact?20:41;
                rows.push(text(v.label,119+j*width,y+baseline,group.length===2&&group===memory?9:10.5,v.fill,width-2));
            });
        }
        if (!active || count>=3 || h.detail || (h.local && settings.show_local_pinned==="false")) continue;
        const x=count++*52;
        pinned.push(text(Array.from(h.name).slice(0,values.length>4?2:3).join(""),x,9,7.6,color,values.length>4?16:25));
        const top=values.length>4?2:1;
        values.forEach((v,j)=>{
            const first=j<top;
            const width=first?(top===2?18:26):52/(values.length-top);
            pinned.push(text(v.short,x+(first?52-top*width+j*width:(j-top)*width),first?9:19,7.2,v.fill,width));
        });
    }
    const height=Math.max(80,Math.min(288,hosts.length*rowHeight+6));
    return {status:{state:failures?"paused":online?"running":"idle",label:"远端监控",observed_at:data.updated_at,expires_at:expires},
        canvas:{height,nodes:[{id:"hosts",group:rows,clip:[26,0,335,height],scroll:{axis:"y",content:Math.max(height,hosts.length*rowHeight+6)}}]},
        pinned:count?{canvas:{width:count*52,nodes:pinned}}:null};
}

