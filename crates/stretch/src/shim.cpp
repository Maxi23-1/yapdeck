// The few functions of signalsmith-stretch that Rust calls. Samples are interleaved.

#include "signalsmith-stretch.h"

#include <cstddef>

namespace {

using Engine = signalsmith::stretch::SignalsmithStretch<float>;

struct Channel {
	float *samples;
	int step;
	float &operator[](int index) const {
		return samples[std::ptrdiff_t(index)*step];
	}
};

struct Interleaved {
	float *samples;
	int channels;
	Channel operator[](int channel) const {
		return {samples + channel, channels};
	}
};

struct Stretch {
	Engine engine;
	int channels;

	Stretch(int channels) : engine(1), channels(channels) {}
	Interleaved view(const float *samples) const {
		return {const_cast<float *>(samples), channels};
	}
};

} // namespace

extern "C" {

Stretch *yd_stretch_new(int channels, int block, int interval, bool spread) {
	try {
		auto *stretch = new Stretch(channels);
		stretch->engine.configure(channels, block, interval, spread);
		return stretch;
	} catch (...) {
		return nullptr;
	}
}

void yd_stretch_free(Stretch *stretch) {
	delete stretch;
}

int yd_stretch_input_latency(const Stretch *stretch) {
	return stretch->engine.inputLatency();
}

int yd_stretch_output_latency(const Stretch *stretch) {
	return stretch->engine.outputLatency();
}

void yd_stretch_pitch(Stretch *stretch, float semitones, float tonality, bool keep_formants) {
	stretch->engine.setTransposeSemitones(semitones, tonality);
	stretch->engine.setFormantSemitones(0, keep_formants);
}

void yd_stretch_start(Stretch *stretch, const float *input, int frames) {
	stretch->engine.outputSeek(stretch->view(input), frames);
}

void yd_stretch_process(Stretch *stretch, const float *input, int in, float *output, int out) {
	stretch->engine.process(stretch->view(input), in, stretch->view(output), out);
}

}
