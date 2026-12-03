"""Write or call a provider of the kinds `canoa-mail` defines, on top of `canoa_sdk`.

A mail backend is a class that subclasses `MailBackend` and implements `describe`, `validate` and `open`; `open` answers a `Mailbox`
subclass. A script that wants a mailbox of an account calls the backends the host loaded through `MailBackendClient`:

```python
from canoa_sdk import providers_of
from canoa_mail_sdk import MailBackendClient

for provider in providers_of(MailBackendClient):
    print(provider.key, provider.client().describe()["title"])
```

The base classes (`providers.py`), the clients (`consumers.py`), the models (`models.py`) and the kinds themselves (`kinds.py`) are
written from `include/canoa-mail.kinds.json`; the helpers the crate also ships are `helpers.py`.
"""

from __future__ import annotations

import canoa_sdk

from . import consumers, kinds, models, providers
from .consumers import *  # noqa: F401,F403
from .helpers import *  # noqa: F401,F403
from .helpers import __all__ as _helpers
from .providers import *  # noqa: F401,F403

# `service` and `providers_of` find the kinds this extension defines, by name, once they are registered.
canoa_sdk.services.register(kinds, consumers)

__all__ = [*providers.__all__, *consumers.__all__, *_helpers, "kinds", "models"]
