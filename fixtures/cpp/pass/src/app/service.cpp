#include "app/service.hpp"

Service::Service(Store* store, Clock* clock) : store_(store), clock_(clock) {}

int Service::place(int order) {
    store_->save(order);
    return clock_->now();
}
