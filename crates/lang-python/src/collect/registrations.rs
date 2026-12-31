//! Virtual subclasses: `Port.register(Adapter)` and `@Port.register`.

use super::{ClassIdentity, FileCollector};
use crate::pending::PendingRegistration;
use crate::syntax::{base_token, decorators, line_of, registration};
use tree_sitter::Node;

impl FileCollector<'_> {
    pub(super) fn record_registration(&mut self, call: Node<'_>) {
        let Some((contract, names)) = registration(call, self.source) else {
            return;
        };
        for implementor in names {
            self.pending.registrations.push(PendingRegistration {
                contract: contract.name.clone(),
                contract_site: contract.token.clone().and_then(|span| self.site(span)),
                adapter_site: implementor.token.and_then(|span| self.site(span)),
                implementor: implementor.name,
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
        for (name, decorator) in decorators(decorated, self.source) {
            let Some(contract) = name.strip_suffix(".register") else {
                continue;
            };
            self.pending.registrations.push(PendingRegistration {
                contract: contract.to_string(),
                contract_site: decorator
                    .child_by_field_name("object")
                    .and_then(base_token)
                    .and_then(|n| self.site(n.byte_range())),
                adapter_site: None,
                implementor: identity.name.clone(),
                file: self.file.relative_path.clone(),
                line: identity.line,
            });
        }
    }
}
