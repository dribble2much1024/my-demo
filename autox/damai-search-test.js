/**
 * 大麦搜索测试脚本（AutoX.js）
 *
 * 作用：打开大麦 -> 点搜索框 -> 输入「薛之谦昆明」-> 点搜索 -> 停在搜索结果页
 * 边界：只做搜索测试，不点演出、不选场次/票档、不提交订单、不涉及支付。
 *
 * 使用前：
 * 1. 安装 AutoX.js，并开启它的无障碍服务；
 * 2. 给 AutoX.js 开启悬浮窗、后台弹出界面权限，并做后台保活设置；
 * 3. 运行本脚本后不要锁屏，观察大麦是否跳到搜索结果页。
 */

var KEYWORD = "薛之谦昆明";
var DAMAI_PACKAGE = "cn.damai";
var TIMEOUT_MS = 15000;

function logMsg(msg) {
    log(msg);
    toast(msg);
}

function sleepMs(ms) {
    sleep(ms);
}

function waitUntil(desc, timeoutMs, fn) {
    var start = new Date().getTime();
    while (new Date().getTime() - start < timeoutMs) {
        var result = fn();
        if (result) return result;
        sleepMs(300);
    }
    log("等待超时：" + desc);
    return null;
}

function clickNode(node) {
    if (!node) return false;
    if (node.click()) return true;

    var parent = node.parent();
    var depth = 0;
    while (parent && depth < 4) {
        if (parent.click()) return true;
        parent = parent.parent();
        depth++;
    }

    var b = node.bounds();
    if (b) {
        return click(b.centerX(), b.centerY());
    }
    return false;
}

function findFirst(selectors) {
    for (var i = 0; i < selectors.length; i++) {
        var node = selectors[i].findOnce();
        if (node) return node;
    }
    return null;
}

function dismissCommonPopups() {
    var texts = ["跳过", "我知道了", "知道了", "关闭"];
    for (var i = 0; i < texts.length; i++) {
        var node = text(texts[i]).findOnce();
        if (node) {
            log("尝试关闭弹窗：" + texts[i]);
            clickNode(node);
            sleepMs(800);
            return;
        }
    }
}

function dumpVisibleTexts() {
    log("---- 当前界面可见文字（调试用）----");
    var nodes = selector().find();
    var count = 0;
    for (var i = 0; i < nodes.length && count < 80; i++) {
        var t = nodes[i].text();
        var d = nodes[i].desc();
        if (t || d) {
            log("text=" + t + " | desc=" + d + " | class=" + nodes[i].className());
            count++;
        }
    }
    log("---- 调试信息结束 ----");
}

function main() {
    auto.waitFor();
    logMsg("开始大麦搜索测试");

    if (!app.launchPackage(DAMAI_PACKAGE)) {
        logMsg("启动大麦失败，请确认已安装大麦");
        return;
    }

    var inDamai = waitUntil("大麦进入前台", TIMEOUT_MS, function () {
        return currentPackage() === DAMAI_PACKAGE;
    });
    if (!inDamai) {
        logMsg("大麦未进入前台，请检查后台弹出界面权限");
        return;
    }

    sleepMs(2500);
    dismissCommonPopups();

    // 第一步：找搜索入口。优先控件，找不到再用顶部区域坐标兜底。
    var searchEntry = waitUntil("搜索入口", 8000, function () {
        return findFirst([
            descContains("搜索"),
            textContains("搜索演出"),
            textContains("搜索"),
            className("android.widget.EditText")
        ]);
    });

    if (searchEntry) {
        log("找到搜索入口，准备点击");
        clickNode(searchEntry);
    } else {
        log("没找到搜索控件，尝试点击顶部搜索栏区域");
        click(device.width * 0.5, device.height * 0.07);
    }
    sleepMs(1500);

    // 第二步：找输入框并输入关键词。
    var inputBox = waitUntil("搜索输入框", 8000, function () {
        return className("android.widget.EditText").findOnce();
    });

    if (!inputBox) {
        logMsg("没找到搜索输入框，脚本停止");
        dumpVisibleTexts();
        return;
    }

    clickNode(inputBox);
    sleepMs(600);

    var typed = false;
    try {
        typed = inputBox.setText(KEYWORD);
    } catch (e) {
        log("控件 setText 失败，改用全局 setText：" + e);
    }
    if (!typed) {
        typed = setText(KEYWORD);
    }
    if (!typed) {
        logMsg("输入关键词失败，脚本停止");
        dumpVisibleTexts();
        return;
    }
    log("已输入：" + KEYWORD);
    sleepMs(1000);

    // 第三步：点「搜索」按钮；找不到时尝试点输入框右侧区域。
    var searchBtn = findFirst([
        text("搜索"),
        desc("搜索"),
        textContains("搜索")
    ]);
    if (searchBtn) {
        clickNode(searchBtn);
    } else {
        log("没找到搜索按钮，尝试点击顶部右侧区域");
        click(device.width * 0.92, device.height * 0.07);
    }

    // 第四步：等待结果页出现「薛之谦」，出现即停，不再点任何演出。
    var result = waitUntil("搜索结果", TIMEOUT_MS, function () {
        return textContains("薛之谦").findOnce();
    });

    if (result) {
        logMsg("搜索测试成功，已停在结果页");
    } else {
        logMsg("未确认到搜索结果，请看当前页面");
        dumpVisibleTexts();
    }
}

main();
