param([string]$DataDir, [string]$Manifest, [string]$App, [string]$Collector, [switch]$Preview, [switch]$ExistingOnly)
$ErrorActionPreference='Stop'
Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing
[Windows.Forms.Application]::EnableVisualStyles()
$recordPath=Join-Path $DataDir 'local-plugins\local-personal.compute-monitor.json'
$sourcePath=Join-Path $DataDir 'compute-plugin-status.json'

$helperReady=$false
try {
    . (Join-Path $PSScriptRoot 'picker.ps1')
    $helperReady=$true
} catch {}
$script:assistUntil=[datetime]::MinValue
$script:guideHostsKey=$null
$script:guideHostsReadyAfter=0
function Get-GuideStep {
    $script:guideIssue=''
    if (!$ExistingOnly -and !(Get-Process -Name daozai-compute-collector -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $Collector })) {return 'launch'}
    if (!(Test-Path -LiteralPath $recordPath)) {return 'plugin'}
    try { $r=Get-Content -LiteralPath $recordPath -Raw -Encoding UTF8 | ConvertFrom-Json }
    catch {return 'unreadable'}
    if (!$r.package) {return 'plugin'}
    if (!$r.enabled -or $r.status_page_disabled) {return 'enable'}
    if ($r.source_grant.File -ne $sourcePath) {return 'file'}
    $nowSeconds=[DateTimeOffset]::UtcNow.ToUnixTimeSeconds()
    $hostsKey=([string]$r.values.hosts)+'|'+([string]$r.values.ssh_options)
    if ($script:guideHostsKey -cne $hostsKey) {
        $script:guideHostsKey=$hostsKey
        # The collector checks settings every two seconds before starting a new sample.
        $script:guideHostsReadyAfter=$nowSeconds+1
    }
    try {
        $configured=ConvertFrom-Json -InputObject $r.values.hosts
        if ($null -eq $configured -or @($configured).Count -eq 0) {return 'empty'}
        $active=@($configured | Where-Object { $_.enabled -in 'true','detail' })
        if ($active.Count -eq 0) {return 'disabled'}
        if ($active | Where-Object { [string]::IsNullOrWhiteSpace($_.name) -or [string]::IsNullOrWhiteSpace($_.target) -or $_.target -eq '未填写' }) {return 'invalid'}
    } catch {return 'invalid'}
    if (!(Test-Path -LiteralPath $sourcePath -PathType Leaf)) {return 'sourceMissing'}
    try {
        $s=Get-Content -LiteralPath $sourcePath -Raw -Encoding UTF8 | ConvertFrom-Json
        if ($s.invalid) {return 'invalid'}
        $lag=$nowSeconds-[double]$s.updated_at
        if ($s.updated_at -gt 0 -and ($lag -ge 90 -or $lag -lt -5)) {return 'stale'}
        if ($s.schema -eq 1 -and $lag -ge -5 -and $lag -lt 90 -and $s.updated_at -ge $script:guideHostsReadyAfter -and @($s.hosts).Count -eq $active.Count) {
            $samples=@($s.hosts)
            $ready=@($samples | Where-Object { $_.sample -and !$_.failed -and $null -ne $_.age -and $_.age -ge 0 -and ($_.age+[Math]::Max(0.0,$lag)) -lt 120 -and ($s.updated_at-$_.age) -ge $script:guideHostsReadyAfter -and
                ($null -ne $_.sample.cpu_load -or $null -ne $_.sample.gpu_load -or $null -ne $_.sample.memory_used -or $null -ne $_.sample.cpu_temperature -or $null -ne $_.sample.gpu_temperature -or $null -ne $_.sample.gpu_memory_used) })
            if ($ready.Count -eq $active.Count) {return 'done'}
            $failed=@($samples | Where-Object { $_.failed })
            if ($failed.Count) {
                $script:guideIssue=[string]$failed[0].issue
                return 'failed'
            }
        }
    } catch {return 'sourceMissing'}
    return 'waiting'
}
$form=New-Object Windows.Forms.Form
$form.Text='岛仔 · 远端监控'
$form.StartPosition='CenterScreen'
$form.FormBorderStyle='FixedDialog'
$form.MaximizeBox=$false
$form.AutoScaleMode='Dpi'
$form.AutoScaleDimensions=New-Object Drawing.SizeF(96,96)
$form.ClientSize=New-Object Drawing.Size(550,342)
$form.BackColor=[Drawing.Color]::White
function Add-GuideText($y,$h,$size,$bold,$color) {
    $l=New-Object Windows.Forms.Label
    $l.Location=New-Object Drawing.Point(26,$y)
    $l.Size=New-Object Drawing.Size(498,$h)
    $style=if($bold){[Drawing.FontStyle]::Bold}else{[Drawing.FontStyle]::Regular}
    $l.Font=New-Object Drawing.Font('Microsoft YaHei UI',$size,$style)
    $l.ForeColor=[Drawing.ColorTranslator]::FromHtml($color)
    $form.Controls.Add($l)
    return $l
}
$fill=New-Object Windows.Forms.CheckBox
$fill.Location=New-Object Drawing.Point(26,161)
$fill.Size=New-Object Drawing.Size(498,32)
$fill.Font=New-Object Drawing.Font('Microsoft YaHei UI',10)
$fill.ForeColor=[Drawing.ColorTranslator]::FromHtml('#245A55')
$fill.Text='在岛仔的文件选择框里帮我填好路径，由我确认打开'
$fill.Checked=$helperReady
$fill.Visible=$false
$fill.Add_CheckedChanged({if(!$fill.Checked){$script:assistUntil=[datetime]::MinValue}})
$form.Controls.Add($fill)
$stage=Add-GuideText 22 24 10 $true '#13776C'
$stage.Width=275
$manual=Join-Path $PSScriptRoot '使用指南.html'
if(!(Test-Path -LiteralPath $manual)){$manual=Join-Path (Split-Path $PSScriptRoot) '使用指南.html'}
$helpLink=New-Object Windows.Forms.LinkLabel
$helpLink.Text='添加远端  /  搭配指标'
$helpLink.Font=New-Object Drawing.Font('Microsoft YaHei UI',9)
$helpLink.LinkColor=[Drawing.ColorTranslator]::FromHtml('#12675F')
$helpLink.Location=New-Object Drawing.Point(300,22)
$helpLink.Size=New-Object Drawing.Size(225,23)
$helpLink.TextAlign='TopRight'
$helpLink.Visible=Test-Path -LiteralPath $manual
$helpLink.Add_LinkClicked({Start-Process -FilePath $manual})
$form.Controls.Add($helpLink)
$headline=Add-GuideText 53 40 16 $true '#17262D'
$desc=Add-GuideText 101 94 11 $false '#31454C'
$action=New-Object Windows.Forms.Button
$action.Location=New-Object Drawing.Point(26,208)
$action.Size=New-Object Drawing.Size(498,45)
$action.FlatStyle='Flat'
$action.FlatAppearance.BorderSize=0
$action.BackColor=[Drawing.ColorTranslator]::FromHtml('#116E65')
$action.ForeColor=[Drawing.Color]::White
$action.Font=New-Object Drawing.Font('Microsoft YaHei UI',11,[Drawing.FontStyle]::Bold)
$form.Controls.Add($action)
$tip=Add-GuideText 269 63 9.5 $false '#50656C'
$tip.AutoEllipsis=$true
function Set-GuideStep([string]$step) {
    if($form.Tag -eq $step -and $step -ne 'failed'){return}
    $form.Tag=$step
    $action.Visible=$true
    $fill.Visible=$helperReady -and $step -eq 'launch'
    $desc.Height=if($step -eq 'launch'){56}else{96}
    $action.BackColor=[Drawing.ColorTranslator]::FromHtml('#116E65')
    $action.ForeColor=[Drawing.Color]::White
    $assisted=$fill.Checked -and [datetime]::UtcNow -lt $script:assistUntil
    if($assisted -and $step -in 'plugin','file'){
        $action.BackColor=[Drawing.ColorTranslator]::FromHtml('#E6F4F1')
        $action.ForeColor=[Drawing.ColorTranslator]::FromHtml('#125F56')
    }
    $stage.Text='远端监控   /   首次设置'
    $tip.Text='设置完成后会自动进入下一步。'
    $tip.Top=if($step -in 'launch','plugin','file','done'){$action.Bottom+16}else{$desc.Bottom+10}
    switch($step){
        'launch' {
            $stage.Text='远端监控    /    首次使用'
            $headline.Text='连接远端 Windows 电脑'
            $desc.Text="启动采集器后，在岛仔安装并授权插件。`r`n准备好可免密 SSH 登录的远端电脑地址。"
            $action.Text='开始设置'
            $tip.Text='以后双击桌面「岛仔（远端监控）」就能使用。'
            if($ExistingOnly){
                $headline.Text='检查已安装的远端监控'
                $desc.Text='正在使用已有采集器。此处只检查配置。'
                $tip.Text='会保留你原来的启动方式、主机和指标设置。'
                $action.Text='检查当前设置'
            }
        }
        'plugin' {
            $stage.Text='第 1 步 / 共 3 步    安装'
            $headline.Text='安装远端监控插件'
            $desc.Text="到岛仔「设置 → 插件 → 已安装 → 开发者工具」。`r`n点「安装本地插件」，确认 plugin.json 后点「打开」。"
            $action.Text='复制插件路径'
            $tip.Text='先复制，在「文件名」框按 Ctrl + V，再点「打开」。'
            if($assisted) {
                $action.Text='没有自动填入？点这里复制路径'
                $tip.Text='助手会帮你填文件名。安装后，打开「远端监控」开关。'
            }
        }
        'enable' {
            $stage.Text='第 1 步 / 共 3 步    启用'
            $headline.Text='打开远端监控'
            $desc.Text='回到岛仔「设置 → 插件 → 已安装」，打开「远端监控」的开关。若已开启，请检查它的详情页是否启用。'
            $action.Visible=$false
        }
        'file' {
            $stage.Text='第 2 步 / 共 3 步    授权'
            $headline.Text='授权读取监控数据'
            $desc.Text="「设置 → 插件 → 已安装」，找到「远端监控」。`r`n点「授权数据源 → 选择并授权读取文件…」。`r`n选 compute-plugin-status.json，点「打开」。"
            $action.Text='复制授权文件路径'
            $tip.Text='先复制，在「文件名」框按 Ctrl + V，点「打开」。'
            if($assisted) {
                $action.Text='没有自动填入？点这里复制路径'
                $tip.Text='这里只选采集器生成的数据文件，不要再选 plugin.json。'
            }
        }
        'stale' {
            $headline.Text='还没收到新的读数'
            $desc.Text='上次更新已超过 90 秒。请检查是否已从桌面「岛仔（远端监控）」启动。'
            $action.Visible=$false
        }
        'sourceMissing' {
            $headline.Text='读不到数据文件'
            $desc.Text='检查采集器是否已启动，以及岛仔「远端监控」授权的数据文件是否仍存在。'
            $action.Visible=$false
        }
        'waiting' {
            $stage.Text='第 3 步 / 共 3 步    连接主机'
            $headline.Text='等待读数'
            $desc.Text='采集器正在尝试连接已启用的主机。岛仔画面每 60 秒刷新一次。'
            $action.Visible=$false
            $tip.Text='超过一分钟仍无读数时，请检查主机是否已启用。'
        }
        'unreadable' {
            $headline.Text='暂时读不到插件设置'
            $desc.Text='请在岛仔里打开「远端监控」设置并保存。助手会自动重试。'
            $action.Visible=$false
        }
        'disabled' {
            $headline.Text='选一台要看的电脑'
            $desc.Text='在岛仔「远端监控 → 监控主机」启用要看的主机，点底部「保存设置」。'
            $action.Visible=$false
        }
        'empty' {
            $stage.Text='第 3 步 / 共 3 步    添加主机'
            $headline.Text='添加第一台远端电脑'
            $desc.Text="在岛仔「远端监控 → 监控主机」点「添加一行」。`r`n把 SSH 地址里的「未填写」换成 用户名@主机 或 SSH 别名。`r`n例如 alex@lab-pc 或 alex@100.101.102.103。"
            $action.Visible=$false
            $tip.Text='保留「自动编号」即可。点岛仔底部「保存设置」，助手会自动检查连接。'
        }
        'done' {
            $stage.Text='远端监控   /   已就绪'
            $headline.Text='已经收到主机读数'
            $desc.Text='展开岛仔查看读数。要继续添加，在「监控主机」点「添加一行」，填 SSH 地址后保存。'
            $action.Text='完成'
            $tip.Text='想收起时看数字？打开「在岛上常驻显示」，指标选「两处都看」或「仅常驻」。'
        }
        'failed' {
            $headline.Text='有主机未连上'
            $desc.Text=switch($script:guideIssue) {
                'ssh_dns' {'找不到主机。核对 SSH 地址，或改填可连接的 IP。'}
                'ssh_auth' {'SSH 登录失败。核对远端用户名和免密登录。'}
                'ssh_trust' {'SSH 主机指纹未通过校验。请在终端核对远端指纹。'}
                'ssh_timeout' {'连接超时。检查远端是否开机、网络是否连通。'}
                'ssh_refused' {'SSH 连接被拒。检查远端 SSH 服务和端口。'}
                'ssh_config' {'检查 SSH 地址。填写 用户名@主机 或已有的 SSH 别名。'}
                'ssh_duplicate' {'这台电脑已在列表中。请检查重复的 SSH 地址。'}
                'ssh_options' {'检查 SSH 端口、私钥路径和主机密钥别名。'}
                'ssh_data' {'远端没有返回数据。检查远端 Windows 的 PowerShell。'}
                default {'展开岛仔查看主机下方的提示。检查 SSH 地址和免密登录。'}
            }
            $action.Visible=$false
            $tip.Text='采集器会自动重试，无需重复授权。'
        }
        default {
            $headline.Text='检查主机设置'
            $desc.Text='把「未填写」换成远端地址，例如 alex@lab-pc。名称可以保留「自动编号」，改完点「保存设置」。'
            $action.Visible=$false
        }
    }
}
$action.Add_Click({
    try {
        switch($form.Tag) {
            'launch' {
                if($helperReady -and $fill.Checked){$script:assistUntil=[datetime]::UtcNow.AddMinutes(5)}
                if(!$ExistingOnly -and !(Get-Process -Name daozai-compute-collector -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $Collector })){
                    Start-Process -FilePath $Collector -ArgumentList ('--app "'+$App+'"') -WorkingDirectory (Split-Path $App) -WindowStyle Hidden
                }
                $tip.Text='正在启动。如有其他版本的采集器，请先退出旧版。'
                $script:started=$true
                Set-GuideStep (Get-GuideStep)
                return
            }
            'done' {$form.Close();return}
            'plugin' {$toCopy=$Manifest}
            'file' {$toCopy=$sourcePath}
            default {return}
        }
        [Windows.Forms.Clipboard]::SetText($toCopy)
        $action.Text='已复制 · 可再次复制'
        if($form.Tag -eq 'plugin') {
            $desc.Text="回到岛仔「设置 → 插件 → 已安装 → 开发者工具」。`r`n点「安装本地插件」，在「文件名」框按 Ctrl + V 后打开。"
            $tip.Text='接下来请打开「远端监控」开关。'
        } else {
            $desc.Text="点「授权数据源 → 选择并授权读取文件…」。`r`n在「文件名」框按 Ctrl + V，再点「打开」。"
            $tip.Text='授权后，在「监控主机」添加远端电脑。'
        }
    } catch { [Windows.Forms.MessageBox]::Show($_.Exception.Message,'操作未完成') | Out-Null }
})
if($Preview){return}
$script:started=$false
$timer=New-Object Windows.Forms.Timer
$timer.Interval=700
$timer.Add_Tick({
    if(!$script:started){return}
    $state=Get-GuideStep
    if($script:assistUntil -ne [datetime]::MinValue -and [datetime]::UtcNow -ge $script:assistUntil){
        $script:assistUntil=[datetime]::MinValue
        $form.Tag=''
    }
    Set-GuideStep $state
    if($state -in 'waiting','done'){$script:assistUntil=[datetime]::MinValue}
    if($state -in 'plugin','file' -and [datetime]::UtcNow -lt $script:assistUntil) {
        $target=if($state -eq 'plugin'){$Manifest}else{$sourcePath}
        if(Set-DaozaiPickerName -App $App -Step $state -Path $target){
            $tip.Text='已填好文件名。核对后点「打开」，也可以取消。'
        }
    }
})
Set-GuideStep 'launch'
$timer.Start()
try {[void]$form.ShowDialog()} finally {$timer.Dispose();$form.Dispose()}
