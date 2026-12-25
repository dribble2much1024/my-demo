/**
 * Muse 脚本同步引导器（AutoX.js）
 *
 * 只需手动粘贴保存一次。以后运行它即可：
 * 1. 从 GitHub 拉取脚本清单 manifest.json
 * 2. 下载清单里的脚本，写入手机「脚本」目录
 * 3. 弹出选择框，选一个脚本立即运行
 *
 * 安全边界：只同步 Muse 写入该仓库 autox/ 目录的脚本；
 * 脚本里不放账号、密码等秘密（仓库是公开的）。
 */

var BASES = [
    "https://raw.githubusercontent.com/dribble2much1024/my-demo/master/autox/",
    "https://cdn.jsdelivr.net/gh/dribble2much1024/my-demo@master/autox/"
];
var SCRIPT_DIR = "/sdcard/脚本/";

function fetchText(path) {
    for (var i = 0; i < BASES.length; i++) {
        try {
            var url = BASES[i] + path + "?t=" + new Date().getTime();
            log("尝试下载：" + url);
            var res = http.get(url);
            if (res && res.statusCode === 200) {
                return res.body.string();
            }
            log("下载失败，状态码：" + (res ? res.statusCode : "无响应"));
        } catch (e) {
            log("下载异常：" + e);
        }
    }
    return null;
}

function main() {
    auto.waitFor();
    toast("正在同步 Muse 脚本…");

    var manifestText = fetchText("manifest.json");
    if (!manifestText) {
        toast("同步失败：拉不到脚本清单，检查网络后重试");
        return;
    }

    var manifest;
    try {
        manifest = JSON.parse(manifestText);
    } catch (e) {
        toast("同步失败：清单解析错误");
        log(e);
        return;
    }

    if (!files.exists(SCRIPT_DIR)) {
        files.createWithDirs(SCRIPT_DIR);
    }

    var titles = [];
    var localPaths = [];
    for (var i = 0; i < manifest.scripts.length; i++) {
        var item = manifest.scripts[i];
        var body = fetchText(item.path);
        if (!body) {
            toast("下载失败：" + item.name);
            continue;
        }
        var localPath = SCRIPT_DIR + item.name;
        files.write(localPath, body);
        log("已同步：" + localPath);
        titles.push(item.title || item.name);
        localPaths.push(localPath);
    }

    if (titles.length === 0) {
        toast("没有同步到任何脚本");
        return;
    }

    toast("同步完成，共 " + titles.length + " 个脚本");
    var index = dialogs.select("选择要运行的脚本", titles);
    if (index < 0) {
        toast("已取消运行，脚本已保存在脚本目录");
        return;
    }
    engines.execScriptFile(localPaths[index]);
}

main();
