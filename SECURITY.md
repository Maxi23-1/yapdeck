# Security

Please report security problems privately through
[GitHub's form](https://github.com/Maxi23-1/yapdeck/security/advisories/new) rather than in an issue.

Worth knowing when you look for them:

- On Windows a component runs inside the audio service. Any program of the signed-in user can send
  audio to it, just as any program can already record from the microphone.
- The phone remote is off by default. When on, it listens on the local network and every request needs
  a random key.
- yt-dlp and its JavaScript runtime are downloaded from their official releases and checked against
  published checksums. They run as separate programs.
