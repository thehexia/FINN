use std::{collections::HashMap, fmt, sync::Arc};

use finn_kernel::{Authorizer, CallError, Module, Origin};

use crate::protocol::{Request, Response};

/// Finds the module for a request and runs it if the user allows.
pub struct Dispatcher {
    modules: HashMap<&'static str, Arc<dyn Module>>,
    authorizer: Arc<dyn Authorizer>,
}

impl fmt::Debug for Dispatcher {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Dispatcher")
            .field("modules", &self.modules.keys())
            .finish_non_exhaustive()
    }
}

impl Dispatcher {
    /// # Panics
    /// If two modules share a capability name, since a grant for one would
    /// apply to the other.
    pub fn new(modules: Vec<Arc<dyn Module>>, authorizer: Arc<dyn Authorizer>) -> Self {
        let mut by_name = HashMap::new();
        for module in modules {
            let name = module.capability().name;
            let previous = by_name.insert(name, module);
            assert!(previous.is_none(), "duplicate module name: {name}");
        }
        Self {
            modules: by_name,
            authorizer,
        }
    }

    pub(crate) async fn dispatch(&self, origin: &Origin, message: &str) -> Response {
        let request: Request = match serde_json::from_str(message) {
            Ok(request) => request,
            Err(error) => return Response::error(None, "invalid_request", error.to_string()),
        };

        let target = request
            .method
            .split_once('.')
            .and_then(|(name, method)| Some((self.modules.get(name)?, method)));
        let Some((module, method)) = target else {
            return Response::from_call(request.id, Err(CallError::UnknownMethod));
        };

        if !self.authorizer.authorize(origin, module.capability()).await {
            return Response::error(
                Some(request.id),
                "permission_denied",
                "the user has not allowed this site",
            );
        }

        Response::from_call(request.id, module.handle(method, request.params).await)
    }
}
