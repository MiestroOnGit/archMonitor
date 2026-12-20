#ifndef APP_SERVICE_HPP
#define APP_SERVICE_HPP

#include "app/store.hpp"

class Service {
public:
    Service(Store* store, Clock* clock);
    int place(int order);

private:
    Store* store_;
    Clock* clock_;
};

#endif
