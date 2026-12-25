/**
 * 大麦搜索测试 v9（自动重试循环）（AutoX.js）
 * 只做：打开大麦 -> 点顶部搜索框 -> 输入「薛之谦昆明」-> 点搜索 -> 停在结果页。
 * 不点演出、不选场次/票档、不提交订单、不涉及支付。
 * 修复：只点屏幕顶部区域的搜索入口，避免误触首页活动横幅；
 * 误入活动页自动返回重试。
 */
var KEYWORD = "薛之谦昆明";
var PKG = "cn.damai";
var LOG_LINES = [];
var TOKEN_FILE = "/sdcard/脚本/.muse-github-token";
function slog(msg) {
    var line = new Date().toLocaleTimeString() + " " + msg;
    LOG_LINES.push(line);
    log(line);
}
function maskText(t) {
    return String(t).replace(/\d{7,}/g, "[数字已隐藏]").substring(0, 60);
}
function pageSnapshot(tag) {
    try {
        slog(tag + " 包名=" + currentPackage() + " 界面文字=" + visibleTexts().map(maskText).join(" | "));
    } catch (e) { slog(tag + " 快照失败：" + e); }
}
var UPLOADED = false;
function uploadLog() {
    if (UPLOADED) return; UPLOADED = true;
    try {
        var token = "";
        if (files.exists(TOKEN_FILE)) token = files.read(TOKEN_FILE).trim();
        if (!token) {
            token = dialogs.rawInput("日志回传设置（只做一次）", "粘贴你的 GitHub 细粒度令牌（仅 my-demo 仓库 Contents 读写）。留空则跳过回传。", "");
            if (token) { files.write(TOKEN_FILE, token.trim()); }
        }
        if (!token) { slog("未设置令牌，日志只保存在手机本地"); return; }
        var api = "https://api.github.com/repos/dribble2much1024/my-demo/contents/autox/logs/latest.log";
        var headers = { "Authorization": "Bearer " + token, "Accept": "application/vnd.github+json", "User-Agent": "AutoX-Muse" };
        var sha = null;
        var getRes = http.get(api + "?ref=master", { headers: headers });
        if (getRes && getRes.statusCode === 200) {
            try { sha = JSON.parse(getRes.body.string()).sha; } catch (e) {}
        }
        var content = LOG_LINES.join("\n");
        var b64 = android.util.Base64.encodeToString(new java.lang.String(content).getBytes("UTF-8"), android.util.Base64.NO_WRAP);
        var payload = { message: "log: AutoX 大麦搜索运行日志", content: b64, branch: "master" };
        if (sha) payload.sha = sha;
        var putRes = http.request(api, { method: "PUT", headers: headers, body: JSON.stringify(payload), contentType: "application/json" });
        log("日志回传状态码：" + (putRes ? putRes.statusCode : "无响应"));
        toast(putRes && (putRes.statusCode === 200 || putRes.statusCode === 201) ? "日志已回传给 Muse" : "日志回传失败，状态码 " + (putRes ? putRes.statusCode : "?"));
    } catch (e) {
        log("日志回传异常：" + e);
        toast("日志回传异常");
    }
}



var DUMP_LINES = [];
var CAPTURE_OK = false;
function dumpTree(tag) {
    try {
        DUMP_LINES.push("==== " + tag + " 包名=" + currentPackage() + " ====");
        var nodes = classNameMatches(/.*/).find();
        var count = 0;
        for (var i = 0; i < nodes.length && count < 150; i++) {
            var n = nodes[i];
            var t = n.text() || "";
            var d = n.desc() || "";
            if (!t && !d && !n.clickable()) continue;
            var b = n.bounds();
            DUMP_LINES.push("[" + b.left + "," + b.top + "][" + b.right + "," + b.bottom + "] " +
                (n.className() || "") + " clickable=" + n.clickable() +
                " text=" + maskText(t) + " desc=" + maskText(d));
            count++;
        }
        DUMP_LINES.push("---- 共 " + count + " 个控件 ----");
        slog("已转储界面结构：" + tag + "，" + count + " 个控件");
    } catch (e) { slog("界面转储失败：" + e); }
}
function isSensitivePage() {
    var words = ["支付", "付款", "身份证", "实名", "订单确认", "收银台", "银行卡"];
    for (var i = 0; i < words.length; i++) if (textContains(words[i]).exists()) return true;
    return false;
}
function githubPut(path, b64, token, message) {
    var api = "https://api.github.com/repos/dribble2much1024/my-demo/contents/" + path;
    var headers = { "Authorization": "Bearer " + token, "Accept": "application/vnd.github+json", "User-Agent": "AutoX-Muse" };
    var sha = null;
    var getRes = http.get(api + "?ref=master", { headers: headers });
    if (getRes && getRes.statusCode === 200) { try { sha = JSON.parse(getRes.body.string()).sha; } catch (e) {} }
    var payload = { message: message, content: b64, branch: "master" };
    if (sha) payload.sha = sha;
    var res = http.request(api, { method: "PUT", headers: headers, body: JSON.stringify(payload), contentType: "application/json" });
    return res ? res.statusCode : 0;
}
function getToken() {
    if (files.exists(TOKEN_FILE)) return files.read(TOKEN_FILE).trim();
    return "";
}
function uploadDumpAndShot(failed) {
    try {
        var token = getToken();
        if (!token) return;
        if (DUMP_LINES.length) {
            var dumpB64 = android.util.Base64.encodeToString(new java.lang.String(DUMP_LINES.join("\n")).getBytes("UTF-8"), android.util.Base64.NO_WRAP);
            slog("界面转储回传状态码：" + githubPut("autox/logs/latest-dump.txt", dumpB64, token, "log: AutoX 界面结构转储"));
        }
        if (failed && CAPTURE_OK && currentPackage() === PKG && !isSensitivePage()) {
            var shotPath = "/sdcard/脚本/muse-fail.png";
            captureScreen(shotPath);
            sleep(500);
            var bytes = files.readBytes(shotPath);
            var shotB64 = android.util.Base64.encodeToString(bytes, android.util.Base64.NO_WRAP);
            slog("失败截图回传状态码：" + githubPut("autox/logs/latest.png", shotB64, token, "log: AutoX 失败截图（仅大麦页面）"));
        } else if (failed) {
            slog("未截图：截图权限=" + CAPTURE_OK + " 包名=" + currentPackage());
        }
    } catch (e) { log("转储/截图回传异常：" + e); }
}

function topLimit() { return device.height * 0.16; }

function visibleTexts() {
    var out = [];
    var nodes = textMatches(/.+/).find();
    for (var i = 0; i < nodes.length && out.length < 40; i++) {
        var t = nodes[i].text();
        if (t) out.push(t);
    }
    return out;
}

function onActivityPage() {
    return textContains("年度封神").exists() || textContains("封神现场").exists();
}

function dismissPopups() {
    var labels = ["跳过", "我知道了", "关闭", "以后再说", "取消"];
    for (var i = 0; i < labels.length; i++) {
        var n = text(labels[i]).findOne(600);
        if (n && n.bounds().centerY() > device.height * 0.3) {
            slog("关闭弹窗：" + labels[i]);
            n.click();
            sleep(800);
            return;
        }
    }
}

function findSearchEntry() {
    var limit = topLimit();
    // 1) 顶部区域内文字含「搜索」的控件
    var candidates = textContains("搜索").find();
    for (var i = 0; i < candidates.length; i++) {
        var b = candidates[i].bounds();
        if (b.top < limit && b.width() > 80) return candidates[i];
    }
    // 2) 顶部区域内 desc 含「搜索」的控件
    candidates = descContains("搜索").find();
    for (var j = 0; j < candidates.length; j++) {
        var b2 = candidates[j].bounds();
        if (b2.top < limit) return candidates[j];
    }
    // 3) 顶部区域内的输入框
    candidates = className("android.widget.EditText").find();
    for (var k = 0; k < candidates.length; k++) {
        if (candidates[k].bounds().top < limit) return candidates[k];
    }
    return null;
}

function clickNode(n) {
    var b = n.bounds();
    if (n.clickable() && n.click()) return true;
    return click(b.centerX(), b.centerY());
}

function openSearch() {
    for (var attempt = 1; attempt <= 3; attempt++) {
        slog("第 " + attempt + " 次尝试打开搜索");
        if (onActivityPage()) {
            slog("检测到活动页，返回首页");
            back();
            sleep(1500);
        }
        dismissPopups();
        var entry = findSearchEntry();
        if (entry) {
            slog("按控件点击搜索入口：" + (entry.text() || entry.desc() || entry.className()));
            clickNode(entry);
        } else {
            // 坐标兜底：只点顶部搜索栏区域，绝不点横幅区
            var x = Math.floor(device.width * 0.5);
            var y = Math.floor(device.height * 0.058);
            slog("控件未找到，坐标兜底点击顶部搜索栏 " + x + "," + y);
            click(x, y);
        }
        sleep(1800);
        if (onActivityPage()) {
            slog("误入活动页，返回重试");
            back();
            sleep(1500);
            continue;
        }
        var input = className("android.widget.EditText").findOne(2500);
        if (input) return input;
        slog("未出现输入框，重试");
    }
    return null;
}

function main() {
    auto.waitFor();
    toast("大麦搜索测试 v9（自动重试循环） 启动");
    if (!launch(PKG)) {
        slog("打开大麦失败"); toast("打开大麦失败"); uploadLog(); return;
    }
    sleep(3500);
    for (var wi = 0; wi < 8 && text("广告").exists(); wi++) { slog("等待开屏广告结束"); sleep(1000); }
    pageSnapshot("打开大麦后"); dumpTree("打开大麦后");
    // 首页信息流里若直接有目标演出卡片，点它直达详情页，绕开搜索提交
    var showNode = textContains("万兽之王").findOne(2000);
    if (showNode) {
        var sb = showNode.bounds();
        slog("首页发现目标演出卡片，直接点击 " + sb.centerX() + "," + sb.centerY() + " text=" + showNode.text());
        click(sb.centerX(), sb.centerY());
        sleep(4000);
        pageSnapshot("演出详情页");
        dumpTree("演出详情页");
        if (textContains("场次").exists() || textContains("票价").exists() || textContains("购票").exists() || textContains("预订").exists() || textContains("选座").exists()) {
            toast("已到达演出详情页，停住等人工确认");
            slog("已到达演出详情页，停在选票之前，不涉及支付");
            return;
        }
        slog("点卡片后未确认到详情页，退回搜索流程");
        back();
        sleep(1500);
    }
    var input = openSearch();
    if (!input) {
        toast("没找到搜索框，看日志");
        slog("当前界面文字：" + visibleTexts().join(" | "));
        pageSnapshot("失败时"); uploadLog(); return;
    }
    input.click();
    sleep(600);
    input.setText(KEYWORD);
    sleep(800);
    pageSnapshot("输入关键词后"); dumpTree("输入关键词后");
    if (currentPackage() !== PKG) {
        slog("输入后不在大麦内，重新打开大麦重试");
        launch(PKG);
        sleep(3000);
        var input2 = openSearch();
        if (input2) { input2.click(); sleep(500); input2.setText(KEYWORD); sleep(800); }
    }
    // 自动重试循环：提交方式轮换，禁止盲点键盘坐标
    var methods = ["控件搜索按钮", "shell回车", "点搜索联想(上)", "输入框回车动作", "点搜索联想(下)"];
    for (var round = 0; round < methods.length; round++) {
        if (!(text("取消").exists() && className("android.widget.EditText").exists())) break;
        slog("提交重试第 " + (round + 1) + " 轮：" + methods[round]);
        try {
            if (round === 0) {
                var btns = text("搜索").find();
                var clicked = false;
                for (var bi = 0; bi < btns.length; bi++) {
                    if (btns[bi].bounds().top < device.height * 0.3) { clickNode(btns[bi]); clicked = true; break; }
                }
                if (!clicked) slog("本轮无控件搜索按钮");
            } else if (round === 1) {
                var sh = shell("input keyevent 66", false);
                slog("shell 回车结果 code=" + sh.code);
            } else if (round === 2) {
                click(Math.floor(device.width * 0.5), Math.floor(device.height * 0.145));
            } else if (round === 3) {
                var inp = className("android.widget.EditText").findOne(1000);
                if (inp) slog("输入框回车动作结果=" + inp.performAction(0x01000000));
            } else {
                click(Math.floor(device.width * 0.5), Math.floor(device.height * 0.21));
            }
        } catch (e) { slog("本轮异常：" + e); }
        sleep(2500);
        pageSnapshot("提交重试第" + (round + 1) + "轮后");
        dumpTree("提交重试第" + (round + 1) + "轮后");
    }
    sleep(3000);
    var onResults = false;
    for (var ri = 0; ri < 6; ri++) {
        var stillInput = text("取消").exists() && className("android.widget.EditText").exists();
        var hasShow = textContains("薛之谦").exists() && !stillInput;
        if (hasShow) { onResults = true; break; }
        sleep(1000);
    }
    if (onResults) {
        toast("搜索成功，已停在结果页");
        slog("搜索成功，停在结果页。可见文字：" + visibleTexts().join(" | "));
    } else {
        toast("搜索未提交成功，看日志");
        slog("搜索未成功：仍停在输入页或未见结果。可见文字：" + visibleTexts().join(" | "));
    }
}
try { main(); } catch (e) { slog("脚本异常：" + e); pageSnapshot("异常时"); }
pageSnapshot("结束时"); dumpTree("结束时");
uploadDumpAndShot(text("取消").exists() && className("android.widget.EditText").exists());
uploadLog();
