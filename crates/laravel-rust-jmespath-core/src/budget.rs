use std::cell::Cell;

use crate::{JmesPathError, LimitKind, Limits};

pub(crate) fn check(actual: usize, max: usize, limit: LimitKind) -> Result<(), JmesPathError> {
    if actual > max {
        return Err(JmesPathError::LimitExceeded { limit, max });
    }
    Ok(())
}

pub(crate) fn add(left: usize, right: usize, max: usize, limit: LimitKind) -> Result<usize, JmesPathError> {
    let count = left
        .checked_add(right)
        .ok_or(JmesPathError::LimitExceeded { limit, max })?;
    check(count, max, limit)?;
    Ok(count)
}

pub(crate) struct Budget {
    pub(crate) limits: Limits,
    steps: Cell<usize>,
    nodes: Cell<usize>,
    bytes: Cell<usize>,
}

impl Budget {
    pub(crate) fn new(limits: Limits) -> Self {
        Self {
            limits,
            steps: Cell::new(0),
            nodes: Cell::new(0),
            bytes: Cell::new(0),
        }
    }

    pub(crate) fn depth(&self, depth: usize) -> Result<(), JmesPathError> {
        check(depth, self.limits.eval_depth(), LimitKind::EvalDepth)
    }

    pub(crate) fn step(&self) -> Result<(), JmesPathError> {
        self.steps(1)
    }

    pub(crate) fn steps(&self, count: usize) -> Result<(), JmesPathError> {
        self.steps.set(add(
            self.steps.get(),
            count,
            self.limits.max_eval_steps(),
            LimitKind::EvalSteps,
        )?);
        Ok(())
    }

    // Charge for bytewise work before calling string and JSON primitives.
    pub(crate) fn scan(&self, bytes: usize) -> Result<(), JmesPathError> {
        self.steps(bytes.div_ceil(256))
    }

    pub(crate) fn allocate(&self, nodes: usize, bytes: usize) -> Result<(), JmesPathError> {
        self.nodes.set(add(
            self.nodes.get(),
            nodes,
            self.limits.max_output_values(),
            LimitKind::OutputValues,
        )?);
        self.bytes.set(add(
            self.bytes.get(),
            bytes,
            self.limits.max_output_bytes(),
            LimitKind::OutputBytes,
        )?);
        Ok(())
    }

    pub(crate) fn string_bytes(&self, bytes: usize) -> Result<(), JmesPathError> {
        check(bytes, self.limits.max_output_bytes(), LimitKind::OutputBytes)
    }
}
