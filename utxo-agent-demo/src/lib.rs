use std::collections::BTreeMap;
use std::fmt;

pub type TicketId = u64;
pub type EventId = u64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Agent {
    Planner,
    Researcher,
    Coder,
    Reviewer,
    Analyzer,
    Verifier,
}

impl Agent {
    pub fn name(self) -> &'static str {
        match self {
            Self::Planner => "planner",
            Self::Researcher => "researcher",
            Self::Coder => "coder",
            Self::Reviewer => "reviewer",
            Self::Analyzer => "analyzer",
            Self::Verifier => "verifier",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Actor {
    Agent(Agent),
    Human,
    Router,
}

impl fmt::Display for Actor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Agent(agent) => f.write_str(agent.name()),
            Self::Human => f.write_str("human"),
            Self::Router => f.write_str("router"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Owner {
    Agent(Agent),
    Human,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    FixLoginBug,
    Research,
    Implement,
    Review,
    Verify,
    Analyze,
}

impl fmt::Display for Command {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::FixLoginBug => "fix-login-bug",
            Self::Research => "research",
            Self::Implement => "implement",
            Self::Review => "review",
            Self::Verify => "verify",
            Self::Analyze => "analyze",
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    pub max_tickets: usize,
    pub token_budget: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_tickets: 20,
            token_budget: 1_000,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChildTask {
    pub agent: Agent,
    pub command: Command,
    pub material: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Transition {
    Delegate {
        result: String,
        tasks: Vec<ChildTask>,
    },
    ReturnToHuman {
        result: String,
    },
    Complete {
        result: String,
    },
}

#[derive(Clone, Debug)]
pub struct Ticket {
    pub id: TicketId,
    pub root: TicketId,
    pub parent: Option<TicketId>,
    pub created_by: EventId,
    pub spent_by: Option<EventId>,
    pub issuer: Actor,
    pub holder: Owner,
    pub command: Command,
    pub materials: Vec<String>,
    pub result: Option<String>,
}

impl Ticket {
    pub fn is_open(&self) -> bool {
        self.spent_by.is_none()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RootStatus {
    Running { open_tickets: usize },
    WaitingForHuman,
    Done(String),
    Cancelled,
    Escalated(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum ControlState {
    Running,
    Cancelled,
    Escalated(String),
}

#[derive(Clone, Debug)]
struct RootControl {
    max_tickets: usize,
    token_budget: u64,
    tokens_spent: u64,
    ticket_count: usize,
    state: ControlState,
    outcome: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SpendKind {
    Delegated,
    ReturnedToHuman,
    Completed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EventKind {
    Opened {
        issuer: Actor,
        holder: Owner,
        command: Command,
    },
    Spent {
        actor: Actor,
        kind: SpendKind,
        outputs: Vec<TicketId>,
    },
    Stopped {
        actor: Actor,
        escalated: bool,
        reason: String,
        inputs: Vec<TicketId>,
    },
}

#[derive(Clone, Debug)]
pub struct Event {
    pub id: EventId,
    pub root: TicketId,
    pub kind: EventKind,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TicketView {
    pub id: TicketId,
    pub root: TicketId,
    pub parent: Option<TicketId>,
    pub issuer: Actor,
    pub holder: Owner,
    pub command: Command,
    pub materials: Vec<String>,
    pub tokens_remaining: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LedgerError {
    NotFound(TicketId),
    AlreadySpent(TicketId),
    NotHolder { ticket: TicketId, actor: Actor },
    RootStopped(TicketId),
    Forbidden,
    NoTasks,
    TicketLimit { root: TicketId, limit: usize },
    BudgetExceeded { root: TicketId, budget: u64 },
    AlreadyStopped(TicketId),
}

impl fmt::Display for LedgerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotFound(id) => write!(f, "ticket {id} does not exist"),
            Self::AlreadySpent(id) => write!(f, "ticket {id} was already spent"),
            Self::NotHolder { ticket, actor } => {
                write!(f, "{actor} does not hold ticket {ticket}")
            }
            Self::RootStopped(root) => write!(f, "root task {root} has been stopped"),
            Self::Forbidden => f.write_str("only a human or the router may freeze a task"),
            Self::NoTasks => f.write_str("delegation must create at least one child ticket"),
            Self::TicketLimit { root, limit } => {
                write!(f, "root task {root} reached its {limit}-ticket limit")
            }
            Self::BudgetExceeded { root, budget } => {
                write!(f, "root task {root} exceeded its {budget}-token budget")
            }
            Self::AlreadyStopped(root) => write!(f, "root task {root} is already stopped"),
        }
    }
}

impl std::error::Error for LedgerError {}

#[derive(Debug, Default)]
pub struct Ledger {
    tickets: BTreeMap<TicketId, Ticket>,
    roots: BTreeMap<TicketId, RootControl>,
    events: Vec<Event>,
    next_ticket: TicketId,
    next_event: EventId,
}

impl Ledger {
    pub fn open_root(
        &mut self,
        first_agent: Agent,
        command: Command,
        materials: Vec<String>,
        limits: Limits,
    ) -> TicketId {
        assert!(limits.max_tickets > 0, "a root needs at least one ticket");
        assert!(limits.token_budget > 0, "a root needs a positive budget");

        let id = self.allocate_ticket();
        let event = self.push_event(
            id,
            EventKind::Opened {
                issuer: Actor::Router,
                holder: Owner::Agent(first_agent),
                command,
            },
        );
        self.tickets.insert(
            id,
            Ticket {
                id,
                root: id,
                parent: None,
                created_by: event,
                spent_by: None,
                issuer: Actor::Router,
                holder: Owner::Agent(first_agent),
                command,
                materials,
                result: None,
            },
        );
        self.roots.insert(
            id,
            RootControl {
                max_tickets: limits.max_tickets,
                token_budget: limits.token_budget,
                tokens_spent: 0,
                ticket_count: 1,
                state: ControlState::Running,
                outcome: None,
            },
        );
        id
    }

    pub fn spend(
        &mut self,
        ticket_id: TicketId,
        actor: Actor,
        transition: Transition,
        cost: u64,
    ) -> Result<Vec<TicketId>, LedgerError> {
        let ticket = self
            .tickets
            .get(&ticket_id)
            .ok_or(LedgerError::NotFound(ticket_id))?
            .clone();
        let root = ticket.root;
        let control = self.roots.get(&root).ok_or(LedgerError::NotFound(root))?;
        let max_tickets = control.max_tickets;
        let token_budget = control.token_budget;
        let tokens_spent = control.tokens_spent;
        let ticket_count = control.ticket_count;

        if control.state != ControlState::Running {
            return Err(LedgerError::RootStopped(root));
        }
        if ticket.spent_by.is_some() {
            return Err(LedgerError::AlreadySpent(ticket_id));
        }
        if !matches!(actor, Actor::Agent(agent) if ticket.holder == Owner::Agent(agent)) {
            return Err(LedgerError::NotHolder {
                ticket: ticket_id,
                actor,
            });
        }

        let (kind, result, outputs) = match transition {
            Transition::Delegate { result, tasks } => {
                if tasks.is_empty() {
                    return Err(LedgerError::NoTasks);
                }
                let outputs = tasks
                    .into_iter()
                    .map(|task| (Owner::Agent(task.agent), task.command, task.material))
                    .collect::<Vec<_>>();
                (SpendKind::Delegated, result, outputs)
            }
            Transition::ReturnToHuman { result } => (
                SpendKind::ReturnedToHuman,
                result,
                vec![(Owner::Human, ticket.command, String::new())],
            ),
            Transition::Complete { result } => (SpendKind::Completed, result, Vec::new()),
        };

        if ticket_count + outputs.len() > max_tickets {
            let reason = format!("ticket limit {max_tickets} reached");
            self.stop_root(root, Actor::Router, reason, true)?;
            return Err(LedgerError::TicketLimit {
                root,
                limit: max_tickets,
            });
        }

        let next_spend = match tokens_spent.checked_add(cost) {
            Some(total) if total <= token_budget => total,
            _ => {
                let reason = format!("token budget {token_budget} reached");
                self.stop_root(root, Actor::Router, reason, true)?;
                return Err(LedgerError::BudgetExceeded {
                    root,
                    budget: token_budget,
                });
            }
        };

        let event = self.push_event(
            root,
            EventKind::Spent {
                actor,
                kind: kind.clone(),
                outputs: self.next_ticket_ids(outputs.len()),
            },
        );

        let spent = self
            .tickets
            .get_mut(&ticket_id)
            .expect("ticket was checked above");
        spent.spent_by = Some(event);
        spent.result = Some(result.clone());

        let mut child_ids = Vec::with_capacity(outputs.len());
        for (holder, command, material) in outputs {
            let child_id = self.allocate_ticket();
            let mut materials = ticket.materials.clone();
            materials.push(result.clone());
            if !material.is_empty() {
                materials.push(material);
            }
            self.tickets.insert(
                child_id,
                Ticket {
                    id: child_id,
                    root,
                    parent: Some(ticket_id),
                    created_by: event,
                    spent_by: None,
                    issuer: actor,
                    holder,
                    command,
                    materials,
                    result: None,
                },
            );
            child_ids.push(child_id);
        }

        let closes_root = kind == SpendKind::Completed && self.open_ticket_ids(root).is_empty();
        let control = self.roots.get_mut(&root).expect("root was checked above");
        control.tokens_spent = next_spend;
        control.ticket_count += child_ids.len();
        if closes_root {
            control.outcome = Some(result);
        }

        Ok(child_ids)
    }

    pub fn freeze(
        &mut self,
        root: TicketId,
        actor: Actor,
        reason: impl Into<String>,
    ) -> Result<EventId, LedgerError> {
        if !matches!(actor, Actor::Human | Actor::Router) {
            return Err(LedgerError::Forbidden);
        }
        self.stop_root(root, actor, reason.into(), false)
    }

    pub fn authorize(&self, actor: Actor, ticket_id: TicketId) -> Result<(), LedgerError> {
        let ticket = self
            .tickets
            .get(&ticket_id)
            .ok_or(LedgerError::NotFound(ticket_id))?;
        let control = self
            .roots
            .get(&ticket.root)
            .ok_or(LedgerError::NotFound(ticket.root))?;

        if control.state != ControlState::Running {
            return Err(LedgerError::RootStopped(ticket.root));
        }
        if ticket.spent_by.is_some() {
            return Err(LedgerError::AlreadySpent(ticket_id));
        }
        if !matches!(actor, Actor::Agent(agent) if ticket.holder == Owner::Agent(agent)) {
            return Err(LedgerError::NotHolder {
                ticket: ticket_id,
                actor,
            });
        }
        Ok(())
    }

    pub fn observe(&self, actor: Actor, ticket_id: TicketId) -> Result<TicketView, LedgerError> {
        let ticket = self
            .tickets
            .get(&ticket_id)
            .ok_or(LedgerError::NotFound(ticket_id))?;
        let control = self
            .roots
            .get(&ticket.root)
            .ok_or(LedgerError::NotFound(ticket.root))?;

        if control.state != ControlState::Running {
            return Err(LedgerError::RootStopped(ticket.root));
        }
        if ticket.spent_by.is_some() {
            return Err(LedgerError::AlreadySpent(ticket_id));
        }
        let can_view = match actor {
            Actor::Router => true,
            Actor::Agent(agent) => ticket.holder == Owner::Agent(agent),
            Actor::Human => ticket.holder == Owner::Human,
        };
        if !can_view {
            return Err(LedgerError::NotHolder {
                ticket: ticket_id,
                actor,
            });
        }
        Ok(TicketView {
            id: ticket.id,
            root: ticket.root,
            parent: ticket.parent,
            issuer: ticket.issuer,
            holder: ticket.holder,
            command: ticket.command,
            materials: ticket.materials.clone(),
            tokens_remaining: control.token_budget - control.tokens_spent,
        })
    }

    pub fn root_status(&self, root: TicketId) -> Option<RootStatus> {
        let control = self.roots.get(&root)?;
        match &control.state {
            ControlState::Cancelled => Some(RootStatus::Cancelled),
            ControlState::Escalated(reason) => Some(RootStatus::Escalated(reason.clone())),
            ControlState::Running => {
                if let Some(outcome) = &control.outcome {
                    Some(RootStatus::Done(outcome.clone()))
                } else if self.tickets.values().any(|ticket| {
                    ticket.root == root && ticket.is_open() && ticket.holder == Owner::Human
                }) {
                    Some(RootStatus::WaitingForHuman)
                } else {
                    Some(RootStatus::Running {
                        open_tickets: self.open_ticket_ids(root).len(),
                    })
                }
            }
        }
    }

    pub fn is_done(&self, root: TicketId) -> bool {
        matches!(self.root_status(root), Some(RootStatus::Done(_)))
    }

    pub fn ticket(&self, ticket_id: TicketId) -> Option<&Ticket> {
        self.tickets.get(&ticket_id)
    }

    pub fn tickets(&self) -> impl Iterator<Item = &Ticket> {
        self.tickets.values()
    }

    pub fn open_ticket_ids(&self, root: TicketId) -> Vec<TicketId> {
        self.tickets
            .values()
            .filter(|ticket| ticket.root == root && ticket.is_open())
            .map(|ticket| ticket.id)
            .collect()
    }

    pub fn trace(&self, root: TicketId) -> Vec<&Event> {
        self.events
            .iter()
            .filter(|event| event.root == root)
            .collect()
    }

    pub fn tokens_spent(&self, root: TicketId) -> Option<u64> {
        self.roots.get(&root).map(|control| control.tokens_spent)
    }

    fn allocate_ticket(&mut self) -> TicketId {
        self.next_ticket += 1;
        self.next_ticket
    }

    fn next_ticket_ids(&self, count: usize) -> Vec<TicketId> {
        (1..=count)
            .map(|offset| self.next_ticket + offset as u64)
            .collect()
    }

    fn push_event(&mut self, root: TicketId, kind: EventKind) -> EventId {
        self.next_event += 1;
        let id = self.next_event;
        self.events.push(Event { id, root, kind });
        id
    }

    fn stop_root(
        &mut self,
        root: TicketId,
        actor: Actor,
        reason: String,
        escalated: bool,
    ) -> Result<EventId, LedgerError> {
        let control = self.roots.get(&root).ok_or(LedgerError::NotFound(root))?;
        if control.state != ControlState::Running || control.outcome.is_some() {
            return Err(LedgerError::AlreadyStopped(root));
        }

        let inputs = self.open_ticket_ids(root);
        let event = self.push_event(
            root,
            EventKind::Stopped {
                actor,
                escalated,
                reason: reason.clone(),
                inputs: inputs.clone(),
            },
        );
        for id in inputs {
            self.tickets
                .get_mut(&id)
                .expect("open ticket was collected above")
                .spent_by = Some(event);
        }
        let control = self.roots.get_mut(&root).expect("root was checked above");
        control.state = if escalated {
            ControlState::Escalated(reason)
        } else {
            ControlState::Cancelled
        };
        Ok(event)
    }
}
