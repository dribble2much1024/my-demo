use std::error::Error;

use utxo_agent_demo::{
    Actor, Agent, ChildTask, Command, EventKind, Ledger, LedgerError, Limits, Owner, TicketId,
    TicketView, Transition,
};

fn main() -> Result<(), Box<dyn Error>> {
    let scenario = std::env::args().nth(1).unwrap_or_else(|| "all".into());
    match scenario.as_str() {
        "all" => {
            normal()?;
            parallel()?;
            freeze()?;
            loop_guard()?;
        }
        "normal" => normal()?,
        "parallel" => parallel()?,
        "freeze" => freeze()?,
        "loop" => loop_guard()?,
        "help" | "-h" | "--help" => print_usage(),
        other => {
            print_usage();
            return Err(format!("unknown scenario: {other}").into());
        }
    }
    Ok(())
}

fn print_usage() {
    println!("UTXO Agent Demo");
    println!("  cargo run                运行全部场景");
    println!("  cargo run -- normal      正常交接");
    println!("  cargo run -- parallel    并行子任务");
    println!("  cargo run -- freeze      根任务冻结与权限回收");
    println!("  cargo run -- loop        20 张票据循环熔断");
}

fn normal() -> Result<(), Box<dyn Error>> {
    section(
        "场景 1：正常交接",
        "旧票消费后永久失效；新票指名交给下一个 Agent，并保留父票血缘。",
    );
    let mut ledger = Ledger::default();
    let root = ledger.open_root(
        Agent::Planner,
        Command::FixLoginBug,
        vec!["用户报告：登录接口偶发 500".into()],
        Limits {
            max_tickets: 32,
            token_budget: 1_000,
        },
    );

    observe(&ledger, Actor::Agent(Agent::Planner), root)?;
    let coder = delegate_one(
        &mut ledger,
        root,
        Agent::Planner,
        ChildTask {
            agent: Agent::Coder,
            command: Command::Implement,
            material: "只修改令牌刷新逻辑".into(),
        },
        "已确认是令牌过期时间处理错误",
        10,
    )?;
    println!("  -> root #{root} 已消费，产生 coder 票据 #{coder}");

    observe(&ledger, Actor::Agent(Agent::Coder), coder)?;
    let reviewer = delegate_one(
        &mut ledger,
        coder,
        Agent::Coder,
        ChildTask {
            agent: Agent::Reviewer,
            command: Command::Review,
            material: "变更文件：auth/token.rs".into(),
        },
        "补丁已完成：刷新前检查剩余有效期",
        15,
    )?;
    println!("  -> coder #{coder} 已消费，产生 reviewer 票据 #{reviewer}");

    observe(&ledger, Actor::Agent(Agent::Reviewer), reviewer)?;
    let verifier = delegate_one(
        &mut ledger,
        reviewer,
        Agent::Reviewer,
        ChildTask {
            agent: Agent::Verifier,
            command: Command::Verify,
            material: "运行登录集成测试".into(),
        },
        "代码审查通过，未发现新的越权路径",
        15,
    )?;
    println!("  -> reviewer #{reviewer} 已消费，产生 verifier 票据 #{verifier}");

    observe(&ledger, Actor::Agent(Agent::Verifier), verifier)?;
    ledger.spend(
        verifier,
        Actor::Agent(Agent::Verifier),
        Transition::Complete {
            result: "登录集成测试全部通过".into(),
        },
        10,
    )?;

    println!("\n完成状态是查表得到的：{:?}", ledger.root_status(root));
    println!("总 token 消耗：{}", ledger.tokens_spent(root).unwrap());
    snapshot(&ledger, root);
    trace(&ledger, root, 0);
    Ok(())
}

fn parallel() -> Result<(), Box<dyn Error>> {
    section(
        "场景 2：并行子任务",
        "不同输出可以并行处理；子票独立关闭，全部未花票消失后根任务才完成。",
    );
    let mut ledger = Ledger::default();
    let root = ledger.open_root(
        Agent::Planner,
        Command::Research,
        vec!["调研两种登录错误处理方案".into()],
        Limits {
            max_tickets: 16,
            token_budget: 200,
        },
    );

    let children = ledger.spend(
        root,
        Actor::Agent(Agent::Planner),
        Transition::Delegate {
            result: "拆分两个互不依赖的调研任务".into(),
            tasks: vec![
                ChildTask {
                    agent: Agent::Researcher,
                    command: Command::Research,
                    material: "调研官方文档".into(),
                },
                ChildTask {
                    agent: Agent::Analyzer,
                    command: Command::Analyze,
                    material: "分析历史错误日志".into(),
                },
            ],
        },
        2,
    )?;
    let (researcher, analyzer) = (children[0], children[1]);
    println!("root #{root} 一次分出两张票：#{researcher} 和 #{analyzer}");
    observe(&ledger, Actor::Agent(Agent::Researcher), researcher)?;
    observe(&ledger, Actor::Agent(Agent::Analyzer), analyzer)?;

    ledger.spend(
        analyzer,
        Actor::Agent(Agent::Analyzer),
        Transition::Complete {
            result: "日志分析完成".into(),
        },
        3,
    )?;
    println!(
        "analyzer #{analyzer} 只关闭自己的票；根任务仍有其他未花票：{:?}",
        ledger.root_status(root)
    );

    ledger.spend(
        researcher,
        Actor::Agent(Agent::Researcher),
        Transition::Complete {
            result: "官方文档调研完成，所有分支均已关闭".into(),
        },
        4,
    )?;
    println!(
        "最后一张未花票 #{researcher} 消费后，整单状态：{:?}",
        ledger.root_status(root)
    );
    snapshot(&ledger, root);
    trace(&ledger, root, 0);
    Ok(())
}

fn freeze() -> Result<(), Box<dyn Error>> {
    section(
        "场景 3：冻结生产权限",
        "下游 Agent 不能叫停上级任务；人类冻结根任务后，所有下游票据同时失去授权。",
    );
    let mut ledger = Ledger::default();
    let root = ledger.open_root(
        Agent::Planner,
        Command::FixLoginBug,
        vec!["修复生产环境登录问题".into()],
        Limits {
            max_tickets: 16,
            token_budget: 200,
        },
    );
    let children = ledger.spend(
        root,
        Actor::Agent(Agent::Planner),
        Transition::Delegate {
            result: "并行修复与回归调研".into(),
            tasks: vec![
                ChildTask {
                    agent: Agent::Coder,
                    command: Command::Implement,
                    material: "修改生产配置".into(),
                },
                ChildTask {
                    agent: Agent::Researcher,
                    command: Command::Research,
                    material: "收集回归样例".into(),
                },
            ],
        },
        2,
    )?;
    let coder = children[0];

    let unauthorized = ledger.freeze(root, Actor::Agent(Agent::Coder), "我不想继续了");
    rejection("coder 试图冻结根任务", &unauthorized.unwrap_err());

    let event = ledger.freeze(root, Actor::Human, "发现越权修改，立即冻结")?;
    println!("人类执行冻结，事件 #{event}；root #{root} 下的未花票全部作废。");

    let permission = ledger.authorize(Actor::Agent(Agent::Coder), coder);
    rejection(
        "生产数据库写入门禁检查 coder 的旧票",
        &permission.unwrap_err(),
    );

    let replay = ledger.spend(
        coder,
        Actor::Agent(Agent::Coder),
        Transition::Complete {
            result: "我认为已经改完了".into(),
        },
        1,
    );
    rejection("coder 拿旧票继续执行", &replay.unwrap_err());

    println!("未花票据数量：{}", ledger.open_ticket_ids(root).len());
    println!("冻结后状态：{:?}", ledger.root_status(root));
    snapshot(&ledger, root);
    trace(&ledger, root, 0);
    Ok(())
}

fn loop_guard() -> Result<(), Box<dyn Error>> {
    section(
        "场景 4：循环熔断",
        "analyzer 与 verifier 每次退单都产生新票；第 20 张票试图创建第 21 张时，由代码强制停止。",
    );
    let mut ledger = Ledger::default();
    let root = ledger.open_root(
        Agent::Planner,
        Command::Analyze,
        vec!["验证市场调研结果".into()],
        Limits {
            max_tickets: 20,
            token_budget: 100,
        },
    );
    let mut current = root;
    let mut actor = Agent::Planner;

    for hop in 1..=20 {
        let view = ledger.observe(Actor::Agent(actor), current)?;
        let next_actor = match actor {
            Agent::Analyzer => Agent::Verifier,
            _ => Agent::Analyzer,
        };
        let next_command = if next_actor == Agent::Verifier {
            Command::Verify
        } else {
            Command::Analyze
        };
        println!(
            "[第 {hop:02} 次交接] {} 消费 #{} -> 指名交给 {}",
            actor.name(),
            view.id,
            next_actor.name()
        );

        match delegate_one(
            &mut ledger,
            current,
            actor,
            ChildTask {
                agent: next_actor,
                command: next_command,
                material: "上一次节点的输出".into(),
            },
            "结果不合格，请另一个节点复核",
            1,
        ) {
            Ok(next) => current = next,
            Err(error @ LedgerError::TicketLimit { .. }) => {
                rejection("代码计数器触发熔断", &error);
                break;
            }
            Err(error) => return Err(error.into()),
        }
        actor = next_actor;
    }

    println!(
        "实际开出 {} 张票，消耗 {} token",
        ledger
            .tickets()
            .filter(|ticket| ticket.root == root)
            .count(),
        ledger.tokens_spent(root).unwrap()
    );
    println!("剩余未花票：{}", ledger.open_ticket_ids(root).len());
    println!("熔断后状态：{:?}", ledger.root_status(root));
    trace(&ledger, root, ledger.trace(root).len().saturating_sub(4));
    Ok(())
}

fn section(title: &str, explanation: &str) {
    println!("\n{}", "=".repeat(72));
    println!("{title}");
    println!("{explanation}");
    println!("{}", "=".repeat(72));
}

fn observe(ledger: &Ledger, actor: Actor, ticket: TicketId) -> Result<TicketView, Box<dyn Error>> {
    let view = ledger.observe(actor, ticket)?;
    println!(
        "[{} 收到票据] #{} command={} parent={:?} 剩余预算={}",
        actor, view.id, view.command, view.parent, view.tokens_remaining
    );
    for (index, material) in view.materials.iter().enumerate() {
        println!("  data[{index}] = {material}");
    }
    Ok(view)
}

fn delegate_one(
    ledger: &mut Ledger,
    ticket: TicketId,
    from: Agent,
    task: ChildTask,
    result: &str,
    cost: u64,
) -> Result<TicketId, LedgerError> {
    let children = ledger.spend(
        ticket,
        Actor::Agent(from),
        Transition::Delegate {
            result: result.into(),
            tasks: vec![task],
        },
        cost,
    )?;
    Ok(children[0])
}

fn rejection(label: &str, error: &LedgerError) {
    println!("[预期拒绝] {label}\n            {error}");
}

fn snapshot(ledger: &Ledger, root: TicketId) {
    println!("\n票据快照：");
    println!("  ID  PARENT  HOLDER      COMMAND          STATE  SPENT_BY");
    for ticket in ledger.tickets().filter(|ticket| ticket.root == root) {
        println!(
            "  {:>2}  {:>6}  {:<11} {:<16} {:<6} {}",
            ticket.id,
            ticket
                .parent
                .map_or_else(|| "-".into(), |id| id.to_string()),
            owner_name(ticket.holder),
            ticket.command.to_string(),
            if ticket.is_open() { "OPEN" } else { "SPENT" },
            ticket
                .spent_by
                .map_or_else(|| "-".into(), |id| id.to_string()),
        );
    }
}

fn owner_name(owner: Owner) -> &'static str {
    match owner {
        Owner::Agent(agent) => agent.name(),
        Owner::Human => "human",
    }
}

fn trace(ledger: &Ledger, root: TicketId, skip: usize) {
    println!("\n审计事件：");
    for event in ledger.trace(root).into_iter().skip(skip) {
        match &event.kind {
            EventKind::Opened {
                issuer,
                holder,
                command,
            } => println!(
                "  #{} OPEN   issuer={issuer} holder={} command={command}",
                event.id,
                owner_name(*holder)
            ),
            EventKind::Spent {
                actor,
                kind,
                outputs,
            } => println!(
                "  #{} SPEND  actor={actor} kind={kind:?} outputs={outputs:?}",
                event.id
            ),
            EventKind::Stopped {
                actor,
                escalated,
                reason,
                inputs,
            } => println!(
                "  #{} STOP   actor={actor} escalated={escalated} inputs={inputs:?} reason={reason}",
                event.id
            ),
        }
    }
}
