/**
 * 大麦搜索测试 v2（AutoX.js）
 * 只做：打开大麦 -> 点顶部搜索框 -> 输入「薛之谦昆明」-> 点搜索 -> 停在结果页。
 * 不点演出、不选场次/票档、不提交订单、不涉及支付。
 * 修复：只点屏幕顶部区域的搜索入口，避免误触首页活动横幅；
 * 误入活动页自动返回重试。
 */
var KEYWORD = "薛之谦昆明";
var PKG = "cn.damai";

function topLimit() { return device.height * 0.16; }

function visibleTexts() {
    var out = [];
    var nodes = classNameMatches(/TextView|EditText/).find();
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
            log("关闭弹窗：" + labels[i]);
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
        log("第 " + attempt + " 次尝试打开搜索");
        if (onActivityPage()) {
            log("检测到活动页，返回首页");
            back();
            sleep(1500);
        }
        dismissPopups();
        var entry = findSearchEntry();
        if (entry) {
            log("按控件点击搜索入口：" + (entry.text() || entry.desc() || entry.className()));
            clickNode(entry);
        } else {
            // 坐标兜底：只点顶部搜索栏区域，绝不点横幅区
            var x = Math.floor(device.width * 0.5);
            var y = Math.floor(device.height * 0.075);
            log("控件未找到，坐标兜底点击顶部搜索栏 " + x + "," + y);
            click(x, y);
        }
        sleep(1800);
        if (onActivityPage()) {
            log("误入活动页，返回重试");
            back();
            sleep(1500);
            continue;
        }
        var input = className("android.widget.EditText").findOne(2500);
        if (input) return input;
        log("未出现输入框，重试");
    }
    return null;
}

function main() {
    auto.waitFor();
    toast("大麦搜索测试 v2 启动");
    if (!launch(PKG)) {
        toast("打开大麦失败");
        return;
    }
    sleep(3500);
    var input = openSearch();
    if (!input) {
        toast("没找到搜索框，看日志");
        log("当前界面文字：" + visibleTexts().join(" | "));
        dialogs.alert("搜索测试失败", "没找到大麦顶部搜索框。\n当前界面文字已写入 AutoX 日志，请截图发给 Muse。");
        return;
    }
    input.click();
    sleep(600);
    input.setText(KEYWORD);
    sleep(800);
    var btn = text("搜索").findOne(2000);
    if (btn && btn.bounds().top < device.height * 0.25) {
        btn.click();
    } else {
        // 键盘回车兜底
        press(66);
    }
    sleep(3000);
    if (textContains("薛之谦").exists()) {
        toast("搜索成功，已停在结果页");
        log("搜索成功，停在结果页。可见文字：" + visibleTexts().join(" | "));
    } else {
        toast("已执行搜索，请确认结果页");
        log("未确认到薛之谦字样。可见文字：" + visibleTexts().join(" | "));
    }
}
main();
