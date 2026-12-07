//! Per-customer extension configuration, event-sourced like everything else.

use common::AggregateId;
use event_store::Version;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::aggregate::{Aggregate, DomainEvent};
use crate::order::{CustomerId, ExtensionConfig, ExtensionError};

/// Events on a customer's extension configuration.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", content = "data")]
pub enum CustomerEvent {
    /// The customer's extension rules were replaced.
    ExtensionConfigured {
        stream_id: AggregateId,
        customer_id: CustomerId,
        config: ExtensionConfig,
    },
}

impl DomainEvent for CustomerEvent {
    fn event_type(&self) -> &'static str {
        match self {
            CustomerEvent::ExtensionConfigured { .. } => "ExtensionConfigured",
        }
    }
}

/// A customer's extension configuration. Its version is the config version.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CustomerExtensions {
    id: Option<AggregateId>,
    #[serde(default)]
    version: Version,
    config: ExtensionConfig,
}

impl CustomerExtensions {
    /// Event stream ID for a customer, kept apart from order IDs.
    pub fn stream_id(customer_id: CustomerId) -> AggregateId {
        let name = format!("customer-extensions:{customer_id}");
        AggregateId::from(Uuid::new_v5(&Uuid::NAMESPACE_OID, name.as_bytes()))
    }

    /// Returns the current rules. Empty if the customer never configured any.
    pub fn config(&self) -> &ExtensionConfig {
        &self.config
    }

    /// Replaces the rules, rejecting invalid ones before they are recorded.
    pub fn configure(
        &self,
        customer_id: CustomerId,
        config: ExtensionConfig,
    ) -> Result<Vec<CustomerEvent>, ExtensionError> {
        config.validate()?;

        if self.id.is_some() && self.config == config {
            return Ok(vec![]);
        }

        Ok(vec![CustomerEvent::ExtensionConfigured {
            stream_id: Self::stream_id(customer_id),
            customer_id,
            config,
        }])
    }
}

impl Aggregate for CustomerExtensions {
    type Event = CustomerEvent;
    type Error = ExtensionError;

    fn aggregate_type() -> &'static str {
        "CustomerExtensions"
    }

    fn id(&self) -> Option<AggregateId> {
        self.id
    }

    fn version(&self) -> Version {
        self.version
    }

    fn set_version(&mut self, version: Version) {
        self.version = version;
    }

    fn apply(&mut self, event: Self::Event) {
        match event {
            CustomerEvent::ExtensionConfigured {
                stream_id, config, ..
            } => {
                self.id = Some(stream_id);
                self.config = config;
            }
        }
    }
}
