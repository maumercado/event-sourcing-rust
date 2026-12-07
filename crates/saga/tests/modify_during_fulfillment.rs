//! A client trying to change an order while the saga is fulfilling it.

use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use common::AggregateId;
use domain::{AddItem, CreateOrder, CustomerId, Money, OrderItem, OrderService};
use event_store::InMemoryEventStore;
use saga::{
    InMemoryShippingService, InventoryService, PaymentResult, PaymentService, ReservationItem,
    ReservationResult, SagaCoordinator, SagaError,
};

/// Inventory service that adds an item to the order while "reserving" stock,
/// which is exactly when a slow external call leaves the door open.
struct MeddlingInventory {
    store: InMemoryEventStore,
    modification_accepted: Arc<Mutex<Option<bool>>>,
}

#[async_trait]
impl InventoryService for MeddlingInventory {
    async fn reserve(
        &self,
        order_id: AggregateId,
        _items: Vec<ReservationItem>,
    ) -> Result<ReservationResult, SagaError> {
        let late_item = OrderItem::new("SKU-LATE", "Late addition", 1, Money::from_cents(9900));
        let result = OrderService::new(self.store.clone())
            .add_item(AddItem::new(order_id, late_item))
            .await;
        *self.modification_accepted.lock().unwrap() = Some(result.is_ok());

        Ok(ReservationResult {
            reservation_id: "RES-1".to_string(),
        })
    }

    async fn release(&self, _reservation_id: &str) -> Result<(), SagaError> {
        Ok(())
    }
}

#[derive(Clone, Default)]
struct RecordingPayment {
    charged: Arc<Mutex<Option<Money>>>,
}

#[async_trait]
impl PaymentService for RecordingPayment {
    async fn charge(
        &self,
        _order_id: AggregateId,
        _customer_id: CustomerId,
        amount: Money,
    ) -> Result<PaymentResult, SagaError> {
        *self.charged.lock().unwrap() = Some(amount);
        Ok(PaymentResult {
            payment_id: "PAY-1".to_string(),
        })
    }

    async fn refund(&self, _payment_id: &str) -> Result<(), SagaError> {
        Ok(())
    }
}

#[tokio::test]
async fn order_cannot_change_once_fulfillment_has_started() {
    let store = InMemoryEventStore::new();
    let orders = OrderService::new(store.clone());

    let cmd = CreateOrder::for_customer(CustomerId::new());
    let order_id = cmd.order_id;
    orders.create_order(cmd).await.unwrap();
    orders
        .add_item_to_order(order_id, "SKU-001", "Widget", 1, Money::from_cents(1000))
        .await
        .unwrap();

    let accepted = Arc::new(Mutex::new(None));
    let inventory = MeddlingInventory {
        store: store.clone(),
        modification_accepted: accepted.clone(),
    };
    let payment = RecordingPayment::default();
    let coordinator = SagaCoordinator::new(
        store,
        inventory,
        payment.clone(),
        InMemoryShippingService::new(),
    );

    coordinator.execute_saga(order_id).await.unwrap();

    let order = orders.get_order(order_id).await.unwrap().unwrap();
    assert_eq!(*accepted.lock().unwrap(), Some(false));
    assert_eq!(*payment.charged.lock().unwrap(), Some(order.total_amount()));
}
