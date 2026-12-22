//! Virtual subclasses: `Port.register(Adapter)` and `@Port.register`.

use super::{ClassIdentity, FileCollector};
use crate::pending::PendingRegistration;
use crate::syntax::{decorator_names, line_of, registration};
use tree_sitter::Node;

impl FileCollector<'_> {
    pub(super) fn record_registration(&mut self, call: Node<'_>) {
        let Some((contract, names)) = registration(call, self.source) else {
            return;
        };
        for implementor in names {
            self.pending.registrations.push(PendingRegistration {
                contract: contract.clone(),
                implementor,
                file: self.file.relative_path.clone(),
                line: line_of(call),
            });
        }
    }

    pub(super) fn record_registering_decorators(
        &mut self,
        node: Node<'_>,
        identity: &ClassIdentity,
    ) {
        let decorated = node.parent().unwrap_or(node);
        for name in decorator_names(decorated, self.source) {
            let Some(contract) = name.strip_suffix(".register") else {
                continue;
            };
            self.pending.registrations.push(PendingRegistration {
                contract: contract.to_string(),
                implementor: identity.name.clone(),
                file: self.file.relative_path.clone(),
                line: identity.line,
            });
        }
    }
}
