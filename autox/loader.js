/**
 * Muse 脚本同步引导器 v3（AutoX.js）
 * 多镜像下载，任一可用即可同步。
 */
var BASES = [
    "https://gh-proxy.com/https://raw.githubusercontent.com/dribble2much1024/my-demo/master/autox/",
    "https://gcore.jsdelivr.net/gh/dribble2much1024/my-demo@master/autox/",
    "https://fastly.jsdelivr.net/gh/dribble2much1024/my-demo@master/autox/",
    "https://cdn.jsdelivr.net/gh/dribble2much1024/my-demo@master/autox/",
    "https://cdn.statically.io/gh/dribble2much1024/my-demo/master/autox/",
    "https://raw.githubusercontent.com/dribble2much1024/my-demo/master/autox/"
];
var SCRIPT_DIR = "/sdcard/脚本/";
var lastError = "";

function fetchText(path) {
    for (var i = 0; i < BASES.length; i++) {
        try {
            var url = BASES[i] + path;
            log("尝试下载：" + url);
            var res = http.get(url, { headers: { "User-Agent": "Mozilla/5.0" } });
            if (res && res.statusCode === 200) return res.body.string();
            lastError = "状态码 " + (res ? res.statusCode : "无响应") + " @ " + BASES[i];
            log("下载失败：" + lastError);
        } catch (e) {
            lastError = e + " @ " + BASES[i];
            log("下载异常：" + lastError);
        }
    }
    return null;
}

function main() {
    auto.waitFor();
    toast("正在同步 Muse 脚本…");
    var manifestText = fetchText("manifest.json");
    if (!manifestText) {
        toast("同步失败：" + lastError);
        dialogs.alert("同步失败", "所有镜像都拉不到脚本清单。\n最后错误：" + lastError + "\n\n请检查手机网络，或把 AutoX 日志截图发给 Muse。");
        return;
    }
    var manifest;
    try { manifest = JSON.parse(manifestText); }
    catch (e) { toast("同步失败：清单解析错误"); log(e); return; }
    if (!files.exists(SCRIPT_DIR)) files.createWithDirs(SCRIPT_DIR);
    var titles = [], localPaths = [];
    for (var i = 0; i < manifest.scripts.length; i++) {
        var item = manifest.scripts[i];
        var body = fetchText(item.path);
        if (!body) { toast("下载失败：" + item.name); continue; }
        var localPath = SCRIPT_DIR + item.name;
        files.write(localPath, body);
        log("已同步：" + localPath);
        titles.push(item.title || item.name);
        localPaths.push(localPath);
    }
    if (titles.length === 0) { toast("没有同步到任何脚本"); return; }
    toast("同步完成，共 " + titles.length + " 个脚本");
    var index = dialogs.select("选择要运行的脚本", titles);
    if (index < 0) { toast("已取消运行，脚本已保存在脚本目录"); return; }
    engines.execScriptFile(localPaths[index]);
}
main();
